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

/** Připomínka nebo časovač a kdy se má ohlásit (v milisekundách). */
data class Polozka(val kdy: Long, val text: String)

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
 * už mělo zaznít a nezaznělo, zůstane, pokud to [naZive] neohlásí sám Jarvis.
 */
fun novyPlan(nove: List<Polozka>, stare: List<Polozka>, hotovoDo: Long, ted: Long, naZive: Boolean): List<Polozka> {
    val dluh = if (naZive) emptyList() else stare.filter { it.kdy <= ted }
    return (nove.filter { it.kdy > hotovoDo } + dluh).distinct().sortedBy { it.kdy }
}

/**
 * Ohlašuje připomínky a časovače, i když je aplikace zavřená, počítač vypnutý nebo telefon mimo
 * domov. Jarvis pošle plán předem a budík pak nastaví sám telefon.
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
    }

    /** Ohlásí, na co přišel čas, a nastaví budík na další. */
    fun ohlas() = synchronized(ZAMEK) {
        val (ted, potom) = plan().partition { it.kdy <= System.currentTimeMillis() }
        if (ted.isNotEmpty()) {
            volby.hotovoDo = ted.last().kdy
            uloz(potom)
            // V otevřené aplikaci je řekne Jarvis sám.
            if (volby.upozornovat && !MainActivity.vepredu) ted.forEach(::ukaz)
        }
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

    /** Na Wi‑Fi si každou čtvrthodinu řekne o nový plán, i když aplikace neběží. */
    fun sleduj() {
        val prace = kde.getSystemService(JobScheduler::class.java)
        if (Pocitac.nacti(volby.pamet) == null) return prace.cancel(PRACE)
        if (prace.getPendingJob(PRACE) != null) return
        val wifi = NetworkRequest.Builder().addTransportType(NetworkCapabilities.TRANSPORT_WIFI).build()
        prace.schedule(
            JobInfo.Builder(PRACE, ComponentName(kde, Dohled::class.java))
                .setPeriodic(15 * 60_000L)
                .setRequiredNetwork(wifi)
                .setPersisted(true)
                .build(),
        )
    }

    /** Aplikace je otevřená, oznámení už nejsou potřeba. */
    fun uklid() = oznameni.cancelAll()

    /** Telefon už k Jarvisovi nepatří. */
    fun odpoj() = synchronized(ZAMEK) {
        Pocitac.zapomen(volby.pamet)
        uloz(emptyList())
        naplanuj()
        sleduj()
        uklid()
    }

    @SuppressLint("MissingPermission") // Bez povolení systém oznámení jen zahodí.
    private fun ukaz(co: Polozka) {
        oznameni.createNotificationChannel(
            NotificationChannel(KANAL, "Připomínky a časovače", NotificationManager.IMPORTANCE_HIGH),
        )
        val pripominka = co.text.startsWith(PRIPOMINKA)
        val text = co.text.removePrefix(PRIPOMINKA)
        val otevrit = PendingIntent.getActivity(
            kde,
            0,
            Intent(kde, MainActivity::class.java),
            PendingIntent.FLAG_IMMUTABLE,
        )
        val hlaseni = Notification.Builder(kde, KANAL)
            .setSmallIcon(R.drawable.upozorneni)
            .setContentTitle(if (pripominka) "Připomínka" else "Jarvis")
            .setContentText(text)
            .setStyle(Notification.BigTextStyle().bigText(text))
            .setCategory(Notification.CATEGORY_REMINDER)
            .setWhen(co.kdy)
            .setShowWhen(true)
            .setAutoCancel(true)
            .setContentIntent(otevrit)
            .build()
        oznameni.notify(co.hashCode(), hlaseni)
    }

    private fun plan(): List<Polozka> {
        val ulozeny = JSONArray(volby.plan)
        return (0 until ulozeny.length()).map(ulozeny::getJSONObject).map { Polozka(it.getLong("kdy"), it.getString("text")) }
    }

    private fun uloz(plan: List<Polozka>) {
        volby.plan = JSONArray(plan.map { JSONObject().put("kdy", it.kdy).put("text", it.text) }).toString()
    }

    companion object {
        const val PRIPOMINKA = "Připomínka: "
        private const val KANAL = "pripominky"
        private const val PRACE = 1
        private val ZAMEK = Any()
    }
}

/** Přišel čas, telefon se znovu zapnul nebo se aplikace aktualizovala. */
@SuppressLint("UnsafeProtectedBroadcastReceiver") // Zvenku ho zavolat nejde a dělá vždy totéž.
class Budik : BroadcastReceiver() {
    override fun onReceive(kde: Context, zprava: Intent) = Upozorneni(kde).run {
        ohlas()
        sleduj()
    }
}

/** Zeptá se Jarvise na plán, když aplikace neběží. */
class Dohled : JobService() {
    override fun onStartJob(prace: JobParameters): Boolean {
        val pocitac = Pocitac.nacti(Volby(this).pamet) ?: return false
        thread(name = "dohled") {
            // Doma nemusí být nikdo nebo počítač spí. Platí pak poslední známý plán.
            runCatching { Upozorneni(this).prijmi(Spojeni(pocitac).plan(), naZive = false) }
            jobFinished(prace, false)
        }
        return true
    }

    override fun onStopJob(prace: JobParameters) = false
}
