package io.github.dyeabel.jarvis

import android.annotation.SuppressLint
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/** Obrazovka s rozhovorem. Všechno se jí hlásí na hlavním vlákně. */
interface Okno {
    /** Poslední zpráva, kterou okno ukazuje. Novější dostane po připojení. */
    val naposledy: Long

    fun pripojeno(pres: Spojeni)

    /** Do prvního stavu chodí, co telefon zmeškal, teprve potom je zpráva [zive]. */
    fun zprava(zprava: JSONObject, zive: Boolean)

    fun nejde(chyba: IOException)
}

/**
 * Jediné spojení, kterým od Luny chodí zprávy. Patří oknu, dokud je vidět, a pak ho převezme
 * [Pozadi], když si to uživatel zapnul. Volá se z hlavního vlákna.
 */
object Zpravy {
    /** Je rozhovor na obrazovce a ve spojení? Připomínku pak řekne Luna, ne oznámení. */
    @Volatile
    var vepredu = false
        private set

    var spojeno = false
        private set

    private val hlavni = Handler(Looper.getMainLooper())
    private var okno: Okno? = null

    @SuppressLint("StaticFieldLeak") // Kontext v něm je celá aplikace, ne okno.
    private var spojeni: Drzeni? = null
    private var prani = Prani<JSONObject>()

    /** Okno je vidět, spojení je od teď jeho. */
    fun pripoj(kde: Context, okno: Okno) {
        this.okno = okno
        zacni(kde)
    }

    /** Okno zmizelo. Nové okno mohlo začít dřív, než to staré skončilo, a tomu se spojení nebere. */
    fun odpoj(kde: Context, ktere: Okno) {
        if (okno !== ktere) return
        okno = null
        ukonci()
        naPozadi(kde)
    }

    /** Telefon už k Luně nepatří. */
    fun konec() {
        okno = null
        prani = Prani()
        spojeno = false
        ukonci()
    }

    /** Bez okna drží spojení, jen dokud běží služba. */
    fun naPozadi(kde: Context) {
        if (okno != null) return
        if (!Pozadi.bezi) return ukonci()
        if (spojeni == null) zacni(kde)
    }

    fun vezmiPrani(cislo: Int): JSONObject? = prani.vezmi(cislo, System.currentTimeMillis())

    private fun zacni(kde: Context) {
        ukonci()
        spojeni = Pocitac.nacti(Volby(kde).pamet)?.let { Drzeni(kde.applicationContext, it, okno) }
    }

    private fun ukonci() {
        spojeni?.konec()
        spojeni = null
        vepredu = false
    }

    /** Jedno vlákno, které spojení otevírá pořád znovu. Co přijde z nahrazeného, se zahodí. */
    private class Drzeni(private val kde: Context, pocitac: Pocitac, private val okno: Okno?) {
        private val volby = Volby(kde)
        private val upozorneni = Upozorneni(kde)
        private val pres = Spojeni(pocitac, kde::rec) { volby.otviratTady }
        private val site = kde.getSystemService(ConnectivityManager::class.java)
        private val probuzeni = Semaphore(0)

        @Volatile
        private var bezi = true

        @Volatile
        private var otevrene: HttpURLConnection? = null

        @Volatile
        private var pokus = 0

        /** Otázka, kterou počítač poslal v tomhle spojení. */
        private var otazka: Long? = null

        private val hlidac = object : ConnectivityManager.NetworkCallback() {
            override fun onAvailable(sit: Network) = probud()

            override fun onBlockedStatusChanged(sit: Network, zakazana: Boolean) {
                if (!zakazana) probud()
            }
        }

        init {
            if (okno == null) site.registerDefaultNetworkCallback(hlidac)
            thread(name = "zpravy") {
                while (bezi && poslouchej()) {
                    if (bezi) cekej()
                }
            }
        }

        private fun probud() {
            pokus = 0
            probuzeni.release()
        }

        private fun cekej() {
            // Bez sítě nemá cenu nic zkoušet, probudí ho až ta další.
            if (okno == null && site.activeNetwork == null) return probuzeni.acquire()
            probuzeni.tryAcquire(prodleva(pokus++, okno != null), TimeUnit.MILLISECONDS)
        }

        /** Vrátí, jestli to má cenu zkoušet znovu. */
        private fun poslouchej(): Boolean {
            // Do prvního stavu chodí, co telefon zmeškal. To už se nahlas neříká.
            var zive = false
            val od = okno?.naposledy ?: volby.videno
            probuzeni.drainPermits()
            try {
                pres.zpravy(od, pozadi = okno == null, ::pripojeno) { zprava ->
                    val predtim = zive
                    if (zprava.optString("typ") == "stav") zive = true
                    naHlavnim { prijmi(zprava, predtim, od) }
                }
            } catch (e: IOException) {
                val odebran = e is Odmitnuto && e.stav == 401
                naHlavnim {
                    when {
                        okno != null -> okno.nejde(e)
                        odebran -> upozorneni.odpoj()
                    }
                }
                if (odebran) return false
            }
            naHlavnim {
                vepredu = false
                otazka = null
                ohlasSpojeni(false)
            }
            return true
        }

        private fun pripojeno(spojeni: HttpURLConnection) {
            otevrene = spojeni
            // Uživatel mohl odejít, zatímco se připojovalo. Tehdy ještě nebylo co zavřít.
            if (!bezi) return spojeni.disconnect()
            naHlavnim {
                zapisVenku()
                okno?.pripojeno(pres)
            }
        }

        /** Počítač řekl, na jakých adresách je mimo domov. */
        private fun zapisVenku() {
            val pocitac = Pocitac.nacti(volby.pamet) ?: return
            if (pocitac.venku == pres.venku && pocitac.tunel == pres.tunel) return
            pocitac.copy(venku = pres.venku, tunel = pres.tunel).uloz(volby.pamet)
            upozorneni.sleduj(znovu = true)
        }

        private fun naHlavnim(co: () -> Unit) {
            hlavni.post { if (Zpravy.spojeni === this) co() }
        }

        fun konec() {
            bezi = false
            if (okno == null) site.unregisterNetworkCallback(hlidac)
            probuzeni.release()
            // Zavření spojení čeká na síť, na hlavní vlákno nepatří.
            thread { otevrene?.disconnect() }
        }

        private fun ohlasSpojeni(ano: Boolean) {
            if (spojeno == ano) return
            spojeno = ano
            Pozadi.prekresli(kde)
        }

        private fun prijmi(zprava: JSONObject, zive: Boolean, od: Long) {
            val id = zprava.optLong("id")
            val videno = volby.videno
            if (id > videno) volby.videno = id
            val typ = zprava.optString("typ")
            if (typ == "stav" && !zive) {
                pokus = 0
                vepredu = okno != null
                ohlasSpojeni(true)
            }
            if (okno != null) {
                // Zprávu ukáže okno, ohlášení z telefonu tím splnilo svůj úkol.
                if (typ == "oznameni" && id > videno) upozorneni.uzOhlasil(zprava.optString("text"), zive)
                return okno.zprava(zprava, zive)
            }
            when (typ) {
                "stav" -> if (!zive) upozorneni.uklidOtazku(otazka)
                "otazka" -> otazka = id
                "plan" -> {
                    upozorneni.prijmi(zprava, naZive = false)
                    if (volby.cekaDoma) thread(name = "domov") { Domov(kde).over() }
                }
            }
            val text = zprava.optString("text")
            // První spojení začíná od nuly a zmeškané je v něm celý starý rozhovor.
            val znam = if (od == 0L && !zive) 0L else videno
            when (coUkazat(typ, id, znam, zprava.optBoolean("dal"), zive)) {
                Ukaz.NIC -> Unit
                Ukaz.ODPOVED -> upozorneni.odpoved(text)
                Ukaz.PRIPSAT -> upozorneni.odpoved(text, if (zprava.optInt("novy") > 0) "\n" else " ")
                Ukaz.OZNAMENI -> upozorneni.prislo(text, zive)
                Ukaz.OTAZKA -> {
                    val detail = zprava.takeUnless { it.isNull("detail") }?.optString("detail")
                    upozorneni.otazka(id, listOfNotNull(text, detail).joinToString("\n"))
                }
                Ukaz.ZRUSIT_OTAZKU -> upozorneni.uklidOtazku(null)
                Ukaz.PRANI -> prani(zprava, id)
            }
        }

        /** Otevřít okno na pozadí Android nedovolí, přání proto počká na ťuknutí. */
        private fun prani(zprava: JSONObject, id: Long) {
            val (co, text) = zprava.optString("co") to zprava.optString("text")
            val popis = popisPrani(co, text, zprava.optInt("hodina", -1), zprava.optInt("minuta", -1))
            val duvod = when {
                co == "klavesa" -> klavesa(kde, text)
                popis == null -> kde.slozVetu(Veta(R.string.umi_novejsi))
                !upozorneni.praniPovolena -> kde.slozVetu(Veta(R.string.oznameni_vypnuta))
                else -> {
                    upozorneni.prani(prani.pridej(zprava, System.currentTimeMillis()), kde.slozVetu(popis))
                    null
                }
            }
            // Na přání bez čísla Luna nečeká.
            if (id == 0L) return
            val stav = if (duvod != null) "chyba" else if (co == "klavesa") "hotovo" else "ceka"
            val telo = JSONObject().put("id", id).put("stav", stav).put("text", duvod.orEmpty())
            thread(name = "otevreno") { runCatching { pres.posli("/otevreno", telo) } }
        }
    }
}
