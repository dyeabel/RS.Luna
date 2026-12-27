package io.github.dyeabel.jarvis

import android.annotation.SuppressLint
import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobParameters
import android.app.job.JobScheduler
import android.app.job.JobService
import android.content.BroadcastReceiver
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject
import java.time.LocalDateTime
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.format.DateTimeParseException
import kotlin.concurrent.thread

/** Na jak dlouho tlačítko v oznámení připomínku odloží. */
private const val ODKLAD_MINUT = 10L

/**
 * Připomínka nebo časovač a kdy se má ohlásit (v milisekundách).
 *
 * O té [odlozena] v telefonu počítač neví, takže ji v plánu od něj čekat nejde.
 */
data class Polozka(val kdy: Long, val text: String, val odlozena: Boolean = false)

private val ZAPIS = DateTimeFormatter.ofPattern("yyyy-MM-dd HH:mm:ss")

/** Čas z počítače je místní, telefon ho bere podle svých hodin. */
fun kdyJe(zapis: String, zona: ZoneId): Long? = try {
    LocalDateTime.parse(zapis, ZAPIS).atZone(zona).toInstant().toEpochMilli()
} catch (_: DateTimeParseException) {
    null
}

/**
 * Nový plán místo starého.
 *
 * Co telefon do [hotovoDo] ohlásil, se nevrátí, i kdyby se hodiny počítače opozdily. Naopak co
 * už mělo zaznít a nezaznělo, zůstane, pokud to [naZive] neohlásí sama Luna.
 *
 * Odložená připomínka zůstane, dokud ji uživatel nezruší. Zrušení se pozná podle toho, že ještě
 * nezazněla a z plánu přesto zmizela.
 */
fun novyPlan(nove: List<Polozka>, stare: List<Polozka>, hotovoDo: Long, ted: Long, naZive: Boolean): List<Polozka> {
    fun jeZrusena(p: Polozka) = p.odlozena && p.text.startsWith("Připomínka: ") &&
        stare.any { !it.odlozena && it.kdy > ted && it.text == p.text } && nove.none { it.text == p.text }
    val dluh = stare.filter { !jeZrusena(it) && (it.odlozena || (!naZive && it.kdy <= ted)) }
    return (nove.filter { it.kdy > hotovoDo } + dluh).distinct().sortedBy { it.kdy }
}

/**
 * Ohlašuje připomínky a časovače, i když je aplikace zavřená, počítač vypnutý nebo telefon mimo
 * domov. Luna pošle plán předem a budík pak nastaví sám telefon.
 */
class Upozorneni(private val kde: Context) {
    private val volby = Volby(kde)
    private val budiky = kde.getSystemService(AlarmManager::class.java)
    private val oznameni = kde.getSystemService(NotificationManager::class.java)

    /** Smí aplikace oznámení ukazovat? */
    val povolena get() = oznameni.areNotificationsEnabled()

    /** Ozve se na minutu přesně? Bez povolení to systém odkládá, aby šetřil baterii. */
    val presna get() = Build.VERSION.SDK_INT < Build.VERSION_CODES.S || budiky.canScheduleExactAlarms()

    val nejblizsi get() = plan().firstOrNull()

    fun prijmi(zprava: JSONObject, naZive: Boolean) = synchronized(ZAMEK) {
        val polozky = zprava.getJSONArray("polozky")
        val nove = (0 until polozky.length()).map(polozky::getJSONObject).mapNotNull { p ->
            kdyJe(p.getString("kdy"), ZoneId.systemDefault())?.let { Polozka(it, p.getString("text")) }
        }
        uloz(novyPlan(nove, plan(), volby.hotovoDo, System.currentTimeMillis(), naZive))
        naplanuj()
        val doma = zprava.optBoolean("doma")
        if (doma != volby.cekaDoma) {
            volby.cekaDoma = doma
            sleduj(znovu = true)
        }
    }

    /** Uživatel přišel domů. V otevřené aplikaci to řekne Luna sama. */
    fun prisel(pripominky: List<String>) {
        if (!volby.upozornovat || MainActivity.vepredu) return
        pripominky.forEach { ukaz(Polozka(System.currentTimeMillis(), it)) }
    }

    /** Ohlásí, na co přišel čas, a nastaví budík na další. */
    fun ohlas() = synchronized(ZAMEK) {
        val (ted, potom) = plan().partition { it.kdy <= System.currentTimeMillis() }
        if (ted.isNotEmpty()) {
            volby.hotovoDo = ted.last().kdy
            uloz(potom)
            // V otevřené aplikaci je řekne Luna sama, o odložených ale neví.
            if (volby.upozornovat) ted.filter { it.odlozena || !MainActivity.vepredu }.forEach(::ukaz)
        }
        naplanuj()
    }

    /** Oznámení [cislo] zmizí a za chvíli se ozve znovu, i bez spojení s počítačem. */
    fun odloz(text: String, cislo: Int) = synchronized(ZAMEK) {
        oznameni.cancel(cislo)
        val znovu = Polozka(System.currentTimeMillis() + ODKLAD_MINUT * 60_000, text, odlozena = true)
        uloz((plan() + znovu).sortedBy { it.kdy })
        naplanuj()
    }

    fun naplanuj() {
        val dalsi = nejblizsi
        val budik = PendingIntent.getBroadcast(kde, 0, Intent(kde, Budik::class.java), PendingIntent.FLAG_IMMUTABLE)
        if (dalsi == null || !volby.upozornovat) return budiky.cancel(budik)
        if (presna) {
            budiky.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, dalsi.kdy, budik)
        } else {
            budiky.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, dalsi.kdy, budik)
        }
    }

    /**
     * Každou čtvrthodinu si řekne o nový plán, i když aplikace neběží. Bez cesty mimo
     * domov jen na Wi‑Fi, jinde by se počítače nedovolal.
     */
    fun sleduj(znovu: Boolean = false) {
        val prace = kde.getSystemService(JobScheduler::class.java)
        val pocitac = Pocitac.nacti(volby.pamet) ?: return prace.cancel(PRACE)
        if (!znovu && prace.getPendingJob(PRACE) != null) return
        prace.schedule(
            JobInfo.Builder(PRACE, ComponentName(kde, Dohled::class.java))
                .setPeriodic(15 * 60_000L)
                // Příchod domů se pozná jen podle toho, že předtím byl telefon jinde.
                .setRequiredNetwork(sit(vsude = pocitac.cestyVenku.isNotEmpty() || volby.cekaDoma))
                .setPersisted(true)
                .build(),
        )
    }

    private fun sit(vsude: Boolean): NetworkRequest {
        val sit = NetworkRequest.Builder().addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        if (vsude) {
            sit.removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
        } else {
            sit.addTransportType(NetworkCapabilities.TRANSPORT_WIFI)
        }
        return sit.build()
    }

    /** Zprávy z [Fronta] odejdou, jakmile bude spojení, i když uživatel aplikaci zavře. */
    fun odesliPozdeji() {
        val pocitac = Pocitac.nacti(volby.pamet) ?: return
        kde.getSystemService(JobScheduler::class.java).schedule(
            JobInfo.Builder(FRONTA, ComponentName(kde, Dohled::class.java))
                .setRequiredNetwork(sit(vsude = pocitac.cestyVenku.isNotEmpty()))
                .setBackoffCriteria(30_000, JobInfo.BACKOFF_POLICY_LINEAR)
                .setPersisted(true)
                .build(),
        )
    }

    /** Zpráva už je moc stará na to, aby odešla sama. */
    @SuppressLint("MissingPermission") // Bez povolení systém oznámení jen zahodí.
    fun neodeslano(popis: String) {
        if (MainActivity.vepredu) return
        val text = "„$popis“ čeká už dlouho. Otevřete Lunu a rozhodněte, jestli to ještě platí."
        oznameni.notify(FRONTA, zaklad("Zpráva zatím neodešla", text).build())
    }

    /** Aplikace je otevřená, oznámení už nejsou potřeba. */
    fun uklid() = oznameni.cancelAll()

    /** Telefon už k Luně nepatří. */
    fun odpoj() = synchronized(ZAMEK) {
        Pocitac.zapomen(volby.pamet)
        Fronta(kde).smaz()
        volby.cekaDoma = false
        uloz(emptyList())
        naplanuj()
        sleduj()
        uklid()
    }

    @SuppressLint("MissingPermission") // Bez povolení systém oznámení jen zahodí.
    private fun ukaz(co: Polozka) {
        val pripominka = co.text.startsWith(PRIPOMINKA)
        val text = co.text.removePrefix(PRIPOMINKA)
        val odlozit = PendingIntent.getBroadcast(
            kde,
            co.hashCode(),
            Intent(kde, Budik::class.java).setAction(ODLOZIT).putExtra("text", co.text).putExtra("cislo", co.hashCode()),
            PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
        )
        val hlaseni = zaklad(if (pripominka) "Připomínka" else "Luna", text)
            .setCategory(Notification.CATEGORY_REMINDER)
            .setWhen(co.kdy)
            .addAction(Notification.Action.Builder(null, "Odložit o $ODKLAD_MINUT minut", odlozit).build())
            .build()
        oznameni.notify(co.hashCode(), hlaseni)
    }

    private fun zaklad(titul: String, text: String): Notification.Builder {
        oznameni.createNotificationChannel(
            NotificationChannel(KANAL, "Připomínky a časovače", NotificationManager.IMPORTANCE_HIGH),
        )
        val otevrit = Intent(kde, MainActivity::class.java)
        return Notification.Builder(kde, KANAL)
            .setSmallIcon(R.drawable.upozorneni)
            .setContentTitle(titul)
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setShowWhen(true)
            .setAutoCancel(true)
            .setContentIntent(PendingIntent.getActivity(kde, 0, otevrit, PendingIntent.FLAG_IMMUTABLE))
    }

    private fun plan(): List<Polozka> {
        val ulozeny = JSONArray(volby.plan)
        return (0 until ulozeny.length()).map(ulozeny::getJSONObject)
            .map { Polozka(it.getLong("kdy"), it.getString("text"), it.optBoolean("odlozena")) }
    }

    private fun uloz(plan: List<Polozka>) {
        val zapis = plan.map { JSONObject().put("kdy", it.kdy).put("text", it.text).put("odlozena", it.odlozena) }
        volby.plan = JSONArray(zapis).toString()
    }

    companion object {
        const val PRIPOMINKA = "Připomínka: "
        const val ODLOZIT = "odlozit"
        private const val KANAL = "pripominky"
        private const val PRACE = 1
        const val FRONTA = 2
        const val NA_WIFI = 3
        const val MIMO_WIFI = 4
        private val ZAMEK = Any()
    }
}

/** Přišel čas, telefon se znovu zapnul nebo se aplikace aktualizovala. */
@SuppressLint("UnsafeProtectedBroadcastReceiver") // Zvenku ho zavolat nejde a dělá vždy totéž.
class Budik : BroadcastReceiver() {
    override fun onReceive(kde: Context, zprava: Intent) = Upozorneni(kde).run {
        if (zprava.action == Upozorneni.ODLOZIT) {
            odloz(zprava.getStringExtra("text").orEmpty(), zprava.getIntExtra("cislo", 0))
        }
        ohlas()
        sleduj()
    }
}

/** Zeptá se Luny na plán, když aplikace neběží, nebo doručí, co čekalo na spojení. */
class Dohled : JobService() {
    override fun onStartJob(prace: JobParameters): Boolean {
        val pocitac = Pocitac.nacti(Volby(this).pamet) ?: return false
        thread(name = "dohled") {
            when (prace.jobId) {
                Upozorneni.FRONTA -> return@thread jobFinished(prace, dorucuj(pocitac))
                Upozorneni.NA_WIFI, Upozorneni.MIMO_WIFI -> {
                    Domov(this).over(prace.jobId)
                    return@thread jobFinished(prace, false)
                }
            }
            // Doma nemusí být nikdo nebo počítač spí. Platí pak poslední známý plán.
            runCatching { Upozorneni(this).prijmi(Spojeni(pocitac).plan(), naZive = false) }
            Domov(this).over()
            jobFinished(prace, false)
        }
        return true
    }

    /** Vrátí, jestli se to má zkusit znovu. */
    private fun dorucuj(pocitac: Pocitac): Boolean {
        val fronta = Fronta(this)
        runCatching { fronta.odesli(Spojeni(pocitac)) }
        val (dal, dlouho) = fronta.vse().partition { it.sama(System.currentTimeMillis()) }
        dlouho.lastOrNull()?.let { Upozorneni(this).neodeslano(it.popis) }
        return dal.isNotEmpty()
    }

    /** Čekající zprávy se zkusí znovu. Dohled přijde na řadu sám za čtvrt hodiny. */
    override fun onStopJob(prace: JobParameters) = prace.jobId == Upozorneni.FRONTA
}
