package io.github.dyeabel.jarvis

import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.util.Log
import kotlin.math.abs

private const val MINUTA_MS = 60_000L

/** Jak dlouho čeká přání na ťuknutí. Starší by už jen překvapilo. */
const val PRANI_PLATI_MS = 10 * MINUTA_MS

/** O kolik se smí rozejít hodiny telefonu a počítače, aby šlo pořád o stejnou připomínku. */
private const val STEJNA_MS = 5 * MINUTA_MS

/** Jak dlouho platí, co telefon ohlásil. Starší už s novou zprávou nesouvisí. */
const val DEN_MS = 24 * 60 * MINUTA_MS

/** Po kolika vteřinách se na pozadí zkouší spojení. Dál už pořád po té poslední. */
private val PRODLEVY = listOf(5L, 10L, 30L, 60L, 120L, 300L)

/**
 * Slova, podle kterých telefon pozná připomínku a časovač. Skládá je `src/reminders.rs` a `src/timers.rs`
 * v řeči, ve které je uživatel zadal, a shodu hlídá zkouška v `src/phone.rs`.
 */
private class Ohlaseni(
    val pripominka: String,
    val zmeskana: String,
    val casovac: String,
    val vcas: String,
    val pozde: String,
) {
    fun jeCasovac(text: String) = text.startsWith(casovac) && (vcas in text || pozde in text)
}

private val OHLASENI = listOf(
    Ohlaseni("Připomínka: ", "Zmeškaná připomínka, ", "Časovač na ", " skončil.", " už dávno skončil."), // protokol
    Ohlaseni("Reminder: ", "Missed reminder, ", "The ", " timer finished.", " timer finished a while ago."), // protokol
)

/** Co se má připomenout. Nic, když [text] připomínka není. */
fun obsahPripominky(text: String): String? =
    OHLASENI.find { text.startsWith(it.pripominka) }?.let { text.removePrefix(it.pripominka) }

/** Jak by zpráva zněla, kdyby přišla včas. */
private fun vcasna(text: String): String {
    for (o in OHLASENI) {
        if (text.startsWith(o.zmeskana)) return o.pripominka + text.substringAfter(": ")
        if (o.jeCasovac(text)) return text.replaceFirst(o.pozde, o.vcas)
    }
    return text
}

/** Co s příchozí zprávou, když aplikace není vidět. */
enum class Ukaz { NIC, ODPOVED, PRIPSAT, OZNAMENI, OTAZKA, ZRUSIT_OTAZKU, PRANI }

/**
 * [videno] je číslo poslední zprávy, kterou telefon dostal, nula znamená žádnou. Do prvního stavu
 * chodí zmeškané, teprve potom [zive]. [dal] připisuje k předchozí odpovědi.
 */
fun coUkazat(typ: String, id: Long, videno: Long, dal: Boolean, zive: Boolean): Ukaz = when (typ) {
    "jarvis", "oznameni" -> when {
        id <= videno || videno == 0L && !zive -> Ukaz.NIC
        typ == "oznameni" -> Ukaz.OZNAMENI
        dal -> Ukaz.PRIPSAT
        else -> Ukaz.ODPOVED
    }
    "otazka" -> Ukaz.OTAZKA
    "vyrizeno" -> Ukaz.ZRUSIT_OTAZKU
    "otevri" -> if (zive) Ukaz.PRANI else Ukaz.NIC
    else -> Ukaz.NIC
}

/** Za kolik milisekund zkusit spojení znovu po [pokus] neúspěších v řadě. */
fun prodleva(pokus: Int, vepredu: Boolean): Long =
    if (vepredu) 2_000 else PRODLEVY[pokus.coerceAtMost(PRODLEVY.lastIndex)] * 1_000

fun platiPrani(vzniklo: Long, ted: Long): Boolean = ted - vzniklo in 0 until PRANI_PLATI_MS

/** Nechá oznámení z [kanal] v liště i po otevření aplikace? */
fun zustane(kanal: String, vzniklo: Long, ted: Long): Boolean = when (kanal) {
    Upozorneni.SPOJENI -> true
    Upozorneni.PRANI -> platiPrani(vzniklo, ted)
    else -> false
}

/** Položka plánu, o které je zpráva [text] od počítače. Telefon ji ještě neohlásil. */
fun uzVPlanu(text: String, ted: Long, plan: List<Polozka>): Polozka? =
    plan.find { !it.odlozena && it.text == text && abs(it.kdy - ted) <= STEJNA_MS }

/**
 * Ohlášení, kterým už telefon sám řekl, co teď říká počítač. Zmeškané a opožděné zprávy se porovnávají
 * s celým posledním dnem, živá jen s posledními minutami, jinak by mlčela denní připomínka.
 */
fun uzZaznelo(text: String, zive: Boolean, ted: Long, ohlasene: List<Polozka>): Polozka? {
    val vcas = vcasna(text)
    val pozde = !zive || vcas != text
    return ohlasene.find { it.text == vcas && if (pozde) ted - it.kdy < DEN_MS else abs(ted - it.kdy) <= STEJNA_MS }
}

/** Je zpráva připomínka nebo časovač, a ne třeba hlídané okno? */
fun jePripominka(text: String) =
    OHLASENI.any { text.startsWith(it.pripominka) || text.startsWith(it.zmeskana) || it.jeCasovac(text) }

/** Zodpověděla se [ukazana] otázka, když telefon nebyl ve spojení? [dosla] je ta, která čeká teď. */
fun otazkaZmizela(ukazana: Long?, dosla: Long?): Boolean = ukazana != null && ukazana != dosla

/** Text oznámení, které na přání čeká. Nic, když ho tahle verze neumí. */
fun popisPrani(co: String, text: String, hodina: Int, minuta: Int): Veta? = when (co) {
    "budik" -> Veta(R.string.prani_budik, listOf("$hodina:${minuta.toString().padStart(2, '0')}"))
    "casovac" -> Veta(R.string.prani_casovac)
    "budiky" -> Veta(R.string.prani_budiky)
    "odkaz" -> Veta(R.string.prani_odkaz)
    "aplikace" -> Veta(R.string.prani_aplikace, listOf(text))
    "hudba" -> Veta(R.string.prani_hudba)
    else -> null
}

/**
 * Přání, která čekají na ťuknutí. Oznámení nese jen číslo, protože aplikaci jde otevřít i zvenku.
 * Čísla začínají časem, takže po novém spuštění staré oznámení neukáže na cizí přání.
 */
class Prani<T> {
    private val cekaji = mutableMapOf<Int, Pair<T, Long>>()
    private var posledni = 0

    fun pridej(co: T, ted: Long): Int {
        cekaji.values.removeAll { !platiPrani(it.second, ted) }
        posledni = if (posledni == 0) (ted / 1_000).toInt() else posledni + 1
        cekaji[posledni] = co to ted
        return posledni
    }

    /** Vydá přání jen jednou, a jen dokud platí. */
    fun vezmi(cislo: Int, ted: Long): T? = cekaji.remove(cislo)?.takeIf { platiPrani(it.second, ted) }?.first
}

/**
 * Drží aplikaci naživu, aby spojení s Lunou vydrželo, i když není vidět. Samotné spojení
 * mají na starosti [Zpravy]. Mikrofonu se nedotýká.
 */
class Pozadi : Service() {
    override fun onBind(zamer: Intent?) = null

    override fun onStartCommand(zamer: Intent?, priznaky: Int, cislo: Int): Int {
        // Oznámení chce systém i od služby, kterou mezitím někdo vypnul.
        val jde = zkus {
            val typ = ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
            startForeground(Upozorneni.TRVALE, Upozorneni(this).trvale(Zpravy.spojeno), typ)
        }
        if (!jde || !maBezet(this)) {
            stopSelf()
            return START_NOT_STICKY
        }
        bezi = true
        Zpravy.naPozadi(this)
        return START_STICKY
    }

    override fun onDestroy() {
        bezi = false
        Zpravy.naPozadi(this)
        super.onDestroy()
    }

    companion object {
        var bezi = false
            private set

        private fun maBezet(kde: Context) = Volby(kde).run { pozadi && Pocitac.nacti(pamet) != null }

        /** Když to systém zrovna nedovolí, zkusí se to při dalším otevření aplikace. */
        fun spust(kde: Context) {
            if (!bezi && maBezet(kde)) zkus { kde.startForegroundService(Intent(kde, Pozadi::class.java)) }
        }

        fun vypni(kde: Context) {
            Volby(kde).pozadi = false
            // Služba, která se teprve rozbíhá, se podle volby zastaví sama. Dřív by to byl pád.
            if (bezi) kde.stopService(Intent(kde, Pozadi::class.java))
            bezi = false
            Zpravy.naPozadi(kde)
        }

        /** Trvalé oznámení řekne, jestli je Luna připojená. */
        fun prekresli(kde: Context) {
            if (bezi) {
                kde.getSystemService(NotificationManager::class.java)
                    .notify(Upozorneni.TRVALE, Upozorneni(kde).trvale(Zpravy.spojeno))
            }
        }

        private fun zkus(co: () -> Unit): Boolean = try {
            co()
            true
        } catch (e: IllegalStateException) {
            Log.w("Luna", "služba na pozadí", e)
            false
        } catch (e: SecurityException) {
            Log.w("Luna", "služba na pozadí", e)
            false
        }
    }
}
