package io.github.dyeabel.jarvis

import android.Manifest
import android.annotation.SuppressLint
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Bitmap
import android.graphics.Typeface
import android.media.RingtoneManager
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import android.provider.MediaStore
import android.text.method.LinkMovementMethod
import android.text.TextUtils
import android.text.format.DateUtils
import android.text.util.Linkify
import android.util.Log
import android.view.Gravity
import android.view.HapticFeedbackConstants
import android.view.MotionEvent
import android.view.View
import android.view.WindowInsets
import android.view.WindowManager
import android.view.accessibility.AccessibilityNodeInfo
import android.view.inputmethod.EditorInfo
import android.widget.Button
import android.widget.EditText
import android.widget.FrameLayout
import android.widget.HorizontalScrollView
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import androidx.core.content.FileProvider
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import org.json.JSONObject
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.text.DateFormat
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/** Kratší stisk tlačítka nahrávání jen zapne, delší trvá do puštění. */
private const val STISK_MS = 400L

/** Co říká stav nahoře: text dostane barvu a kruh vedle něj pohyb. */
private enum class Ton { KLID, MIMO, PRACUJE, CEKA, CHYBA }

/**
 * [vlozeno] je začátek textu nebo odkaz, který uživatel k větě přidal, [fotek] počet fotek
 * a [kdo] model, který odpověď zpracoval. Formátovaná odpověď se skládá z [kusy].
 */
private class Zprava(
    val id: Long,
    val typ: String,
    val text: String,
    val vlozeno: String = "",
    val fotek: Int = 0,
    val soubory: List<String> = emptyList(),
    val nahledy: List<Bitmap> = emptyList(),
    val kdo: String = "",
    val kusy: MutableList<Kus> = mutableListOf(),
    val obrazek: Long = 0,
)

/** Dlouhá práce, která na počítači běží pro tenhle telefon. */
private data class Prace(val id: Long, val text: String, val postup: String)

/** Podle téhle značky se v bublině najde text, ke kterému přibude další věta. */
private const val BUBLINA = "bublina"

private const val VYFOTIT = 11
private const val VYBRAT = 12
private const val VYBRAT_SOUBOR = 13

private class Otazka(val id: Long, val text: String, val detail: String?, val pevna: Boolean)

class MainActivity : Obrazovka() {
    private val hlavni = Handler(Looper.getMainLooper())
    private val prace = Executors.newSingleThreadExecutor()
    private val mluvi = Executors.newSingleThreadExecutor()
    private val prehravac = Prehravac { volby.rychlost }
    private val otevirani = Otevirani(this)
    private val fronta by lazy { Fronta(this) }
    private val obrazky by lazy { Obrazky(applicationContext) }

    private var spojeni: Spojeni? = null
    private var sledovani: Sledovani? = null
    private var nahravka: Nahravka? = null
    private var poznaKonec = false

    /** Rozhovor, který po odpovědi sám pokračuje. */
    private var hovor: Hovor? = null
    private var pracuje = false

    /** Kolik zpráv se ještě chystá nahlas. */
    private var chystaSe = 0
    private var otazka: Otazka? = null
    private var naposledy = 0L

    // Podle tohohle jde obrazovka kdykoli nakreslit znovu, třeba v jiných barvách.
    private val zaznam = mutableListOf<Zprava>()
    private val prilohy = mutableListOf<Priloha>()

    /** Náhledy odeslaných fotek čekají, až Luna potvrdí, že větu dostala. */
    private val odeslane = ArrayDeque<List<Bitmap>>()
    private var bezi = emptyList<Prace>()
    private var hlaseni = ""
    private var ton = Ton.KLID

    private lateinit var kruh: Reaktor
    private lateinit var stav: TextView
    private lateinit var rozhovor: LinearLayout
    private lateinit var posuvnik: ScrollView
    private lateinit var karta: LinearLayout
    private lateinit var mikrofon: LinearLayout
    private lateinit var mikrofonKruh: Reaktor
    private lateinit var mikrofonPopis: TextView
    private lateinit var konecHovoru: View
    private var vstup: EditText? = null
    private lateinit var prilozeno: LinearLayout
    private lateinit var cekajici: LinearLayout
    private lateinit var bezici: LinearLayout

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        obrazky.uklid()
        spojeni = Pocitac.nacti(volby.pamet)?.let(::spojeniS)
        naposledy = volby.smazanoDo
        if (spojeni != null) hledam()
        ukaz()
        if (savedInstanceState == null) prevezmi(intent)
        // Zkouška v emulátoru nemá kameru. Ve vydané verzi tahle cesta není.
        if (BuildConfig.DEBUG) intent.getStringExtra("kod")?.let(::sparuj)
    }

    override fun onNewIntent(novy: Intent) {
        super.onNewIntent(novy)
        prevezmi(novy)
    }

    override fun onStart() {
        super.onStart()
        // Mezitím mohl uživatel něco změnit v nastavení.
        if (spojeni != null && Pocitac.nacti(volby.pamet) == null) prejdiNa(null)
        if (zaznam.removeAll { it.id <= volby.smazanoDo }) ukaz() else prekresliPriZmene()
        val nezhasinat = WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON
        if (volby.nezhasinat) window.addFlags(nezhasinat) else window.clearFlags(nezhasinat)
        if (spojeni != null) {
            upozorneni.uklid()
            upozorneni.ohlas()
            upozorneni.sleduj()
            ukazFrontu()
        }
        sleduj()
    }

    override fun onResume() {
        super.onResume()
        if (!mluvitHned) return
        mluvitHned = false
        if (spojeni == null || nahravka != null) return
        nahravej(sama = true)
        if (volby.hovor && nahravka != null) zacniHovor()
    }

    override fun onStop() {
        sledovani?.konec()
        sledovani = null
        ukonciHovor()
        ticho()
        super.onStop()
    }

    override fun onDestroy() {
        prace.shutdown()
        mluvi.shutdown()
        super.onDestroy()
    }

    // Spojení

    private fun spojeniS(pocitac: Pocitac) = Spojeni(pocitac) { volby.otviratTady }

    private fun sleduj() {
        if (sledovani == null) sledovani = spojeni?.let { Sledovani(it) }
    }

    /** Drží spojení se zprávami, dokud je aplikace vidět. */
    private inner class Sledovani(private val pres: Spojeni) {
        @Volatile
        private var bezi = true

        @Volatile
        private var otevrene: HttpURLConnection? = null

        init {
            thread(name = "zpravy") {
                while (bezi) {
                    // Do prvního stavu chodí, co telefon zmeškal. To už se nahlas neříká.
                    var zive = false
                    try {
                        pres.zpravy(naposledy, { otevrene = it; naHlavnim { zapisVenku(pres.venku, pres.tunel); odlozOtazku(); posliFrontu() } }) { zprava ->
                            val nahlas = zive
                            if (zprava.optString("typ") == "stav") zive = true
                            naHlavnim { prijmi(zprava, nahlas) }
                        }
                    } catch (e: Odmitnuto) {
                        if (e.stav == 401) return@thread naHlavnim { odebran() }
                        naHlavnim { ukazStav(e.message.orEmpty(), Ton.CHYBA) }
                    } catch (_: IOException) {
                        naHlavnim { hledam() }
                    }
                    if (bezi) {
                        vepredu = false
                        SystemClock.sleep(2_000)
                    }
                }
            }
        }

        private fun naHlavnim(co: () -> Unit) {
            hlavni.post { if (bezi) co() }
        }

        fun konec() {
            bezi = false
            vepredu = false
            // Zavření spojení čeká na síť, na hlavní vlákno nepatří.
            thread { otevrene?.disconnect() }
        }
    }

    private fun prijmi(zprava: JSONObject, nahlas: Boolean) {
        val id = zprava.optLong("id")
        val text = zprava.optString("text")
        when (zprava.optString("typ")) {
            "stav" -> {
                vepredu = true
                pracuje = zprava.optString("stav") == "pracuji"
                if (zprava.optString("stav") in listOf("hotovo", "chyba")) hovor?.odezva()
                when (zprava.optString("stav")) {
                    "pracuji" -> {
                        val kdo = zprava.optString("kdo")
                        ukazStav(text.ifEmpty { "Pracuji" } + if (kdo.isEmpty()) "" else " · $kdo", Ton.PRACUJE)
                    }
                    "ceka" -> ukazStav("Čeká na vaši odpověď", Ton.CEKA)
                    "chyba" -> ukazStav(text, Ton.CHYBA)
                    else -> ukazStav("Připojeno", Ton.KLID)
                }
            }
            "plan" -> {
                upozorneni.prijmi(zprava, naZive = true)
                if (volby.cekaDoma) thread(name = "domov") { Domov(applicationContext).over() }
                nabidniUpozorneni()
            }
            // Staré přání by po návratu do aplikace jen překvapilo.
            "otevri" -> if (nahlas) otevirani.proved(zprava)?.let { ukazStav(it, Ton.CHYBA) }
            "prace" -> {
                val vse = zprava.optJSONArray("prace")
                bezi = List(vse?.length() ?: 0) { i ->
                    vse!!.getJSONObject(i).run { Prace(optLong("id"), optString("text"), optString("postup")) }
                }
                ukazPrace()
            }
            "obrazek" -> if (id > naposledy) {
                naposledy = id
                pridej(Zprava(id, "obrazek", text, obrazek = zprava.optLong("obrazek")), nahlas)
            }
            "vyrizeno" -> if (id == otazka?.id) odlozOtazku()
            "otazka" -> {
                val detail = zprava.takeUnless { it.isNull("detail") }?.optString("detail")
                hovor?.odezva()
                otazka = Otazka(id, text, detail, zprava.optBoolean("pevne")).also(::ukazOtazku)
                zavibruj(karta)
                // Než na otázku dojde řada, může ji uživatel vyřídit.
                if (nahlas) rekni(id) { otazka?.id == id }
            }
            "vy", "jarvis", "oznameni" -> if (id > naposledy) {
                naposledy = id
                val typ = zprava.optString("typ")
                if (typ == "jarvis") hovor?.odezva()
                if (typ == "vy") ukazFrontu()
                val fotek = zprava.optInt("fotek")
                val nahledy = if (fotek > 0) odeslane.removeFirstOrNull().orEmpty() else emptyList()
                val soubory = zprava.optJSONArray("soubory")?.let { s -> List(s.length()) { s.optString(it) } }.orEmpty()
                val kus = zprava.optJSONArray("bloky")?.let { Kus(zprava.optInt("novy"), it) }
                val rozdelana = zaznam.lastOrNull()?.takeIf { it.kusy.isNotEmpty() && kus != null && zprava.optBoolean("dal") }
                if (rozdelana != null) {
                    rozdelana.kusy += kus!!
                    rozhovor.getChildAt(rozhovor.childCount - 1)?.findViewWithTag<TextView>(BUBLINA)?.text = odpoved(rozdelana)
                    dolu()
                } else {
                    val nova = Zprava(id, typ, text, zprava.optString("vlozeno"), fotek, soubory, nahledy, zprava.optString("kdo"))
                    kus?.let { nova.kusy += it }
                    pridej(nova, nahlas)
                }
                if (typ == "jarvis" && nahlas) rekni(id)
                if (typ == "oznameni") {
                    zavibruj(rozhovor)
                    if (nahlas) {
                        cinkni()
                        rekni(id)
                    }
                }
            }
        }
    }

    /** Zeptá se, až když má smysl odpovědět ano: něco už naplánované je. */
    private fun nabidniUpozorneni() {
        val chybi = !upozorneni.povolena || !upozorneni.presna
        if (!chybi || !volby.upozornovat || volby.zeptanoUpozorneni) return
        if (upozorneni.nejblizsi == null || nahravka != null || otazka != null) return
        volby.zeptanoUpozorneni = true
        dotaz(
            "Připomínky i se zavřenou aplikací",
            "Telefon vám je může ohlásit, i když Lunu zrovna nemáte otevřenou nebo nejste doma. " +
                "Potřebuje povolit oznámení, a aby se ozval přesně, i „Budíky a připomínky“.",
            "Povolit",
            "Teď ne",
        ) { povolUpozorneni() }
    }

    /** Hlas může být vypnutý, připomínka má být slyšet i tak. */
    private fun cinkni() {
        if (nahravka != null) return
        runCatching {
            RingtoneManager.getRingtone(this, RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION))?.play()
        }
    }

    private fun posli(cesta: String, telo: JSONObject) = naPozadi({ it.posli(cesta, telo) }) {}

    /** Provede volání mimo hlavní vlákno a s výsledkem se na něj vrátí. */
    private fun <T> naPozadi(co: (Spojeni) -> T, potom: (T) -> Unit) {
        val pres = spojeni ?: return
        prace.execute {
            val vysledek = runCatching { co(pres) }
            hlavni.post {
                if (isDestroyed) return@post
                vysledek.onSuccess(potom).onFailure { chyba ->
                    when {
                        chyba is Odmitnuto && chyba.stav == 401 -> odebran()
                        chyba is Odmitnuto -> ukazStav(chyba.message.orEmpty(), Ton.CHYBA)
                        chyba is Nedostupna -> ukazStav("Neodesláno, Luna není v síti", Ton.CHYBA)
                        else -> ukazStav("Spojení se přerušilo, nevím, jestli to Luna dostala", Ton.CHYBA)
                    }
                    if (hovor != null && vysledek.isFailure) ukonciHovor()
                }
            }
        }
    }

    /** Pošle zprávu, a když se spojit nejde, nechá ji počkat. S odpovědí volá [potom] jen odeslaná. */
    private fun posliNeboPockej(
        cesta: String,
        telo: ByteArray,
        typ: String,
        popis: String,
        prevzato: () -> Unit = {},
        potom: (JSONObject) -> Unit = {},
    ) = naPozadi({
        try {
            it.posliNove(cesta, telo, typ)
        } catch (e: Nedostupna) {
            if (!fronta.pridej(cesta, telo, typ, popis)) throw e
            null
        }
    }) { odpoved ->
        prevzato()
        if (odpoved != null) return@naPozadi potom(odpoved)
        if (hovor != null) ukonciHovor()
        ukazStav("Luna není v síti, zpráva počká", Ton.MIMO)
        ukazFrontu()
        upozorneni.odesliPozdeji()
    }

    /** Spojení je zpátky, odejde, co na něj čekalo. Starší zprávu jen tu, kterou uživatel [schvalil]. */
    private fun posliFrontu(schvalil: Long? = null) {
        if (fronta.vse().isEmpty()) return
        naPozadi({ pres -> runCatching { fronta.odesli(pres, schvalil) }.exceptionOrNull() }) { chyba ->
            ukazFrontu()
            when (chyba) {
                null -> Unit
                is Odmitnuto -> ukazStav(chyba.message.orEmpty(), Ton.CHYBA)
                else -> ukazStav("Neodesláno, Luna není v síti", Ton.CHYBA)
            }
        }
    }

    // Hlas

    /** Přečte zprávu, až dozní ty před ní. */
    private fun rekni(id: Long, plati: () -> Boolean = { true }) {
        val pres = spojeni ?: return
        if (!volby.nahlas || nahravka != null) return
        val umlceno = prehravac.umlceno
        chystaSe++
        mluvi.execute {
            stahni(pres, id, umlceno, plati)
            hlavni.post { chystaSe-- }
        }
    }

    private fun stahni(pres: Spojeni, id: Long, umlceno: Int, plati: () -> Boolean) {
        // Další věty se stahují, zatímco první už hraje.
        var veta = 0
        var vet = 1
        while (veta < vet && umlceno == prehravac.umlceno) {
            // Hlas může být u počítače vypnutý. Text je na obrazovce tak jako tak.
            val zvuk = runCatching { pres.zvuk(id, veta) }.getOrNull() ?: return
            vet = zvuk.vet
            veta++
            hlavni.post {
                if (umlceno == prehravac.umlceno && sledovani != null) prehravac.prehraj(zvuk.wav, plati)
            }
        }
    }

    private fun ticho() = prehravac.ticho()

    /** [sama] pozná konec věty. Jinak nahrává, dokud uživatel tlačítko nepustí nebo na něj neťukne. */
    private fun nahravej(sama: Boolean = false) {
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            return vysvetliMikrofon()
        }
        ticho()
        nahravka = try {
            Nahravka(if (hovor == null) 70 else 100)
        } catch (_: IllegalStateException) {
            hovor = null
            popisMikrofon()
            return ukazStav("Mikrofon používá jiná aplikace", Ton.CHYBA)
        }
        zavibruj(mikrofon, HapticFeedbackConstants.VIRTUAL_KEY)
        poznaKonec = sama
        popisMikrofon()
        nahravka?.takeIf { sama }?.let(::hlidejKonec)
    }

    private fun hlidejKonec(ktera: Nahravka) {
        hlavni.postDelayed({
            if (nahravka !== ktera) return@postDelayed
            when (ktera.odmlka.stav) {
                Odmlka.Stav.POSLOUCHA -> hlidejKonec(ktera)
                Odmlka.Stav.DOMLUVENO -> domluveno(true)
                Odmlka.Stav.NIC -> {
                    ukonciHovor()
                    ukazStav("Nic jsem nezaslechla", Ton.KLID)
                }
            }
        }, 100)
    }

    /** Google Play chce vysvětlení dřív, než se systém zeptá na povolení. */
    private fun vysvetliMikrofon() {
        dotaz(
            "Mikrofon pro mluvení s Lunou",
            "Aplikace nahrává, jen když držíte tlačítko nebo jste ťuknutím začali rozhovor. " +
                "Ten skončí sám, když chvíli nic neřeknete nebo aplikaci opustíte. " +
                "Nahrávka jde šifrovaně rovnou do vašeho počítače, kde se přepíše na text a smaže. " +
                "Nikomu dalšímu se neposílá.",
            "Pokračovat",
            "Teď ne",
        ) { requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1) }
    }

    /** Uživatel jen ťukl, místo aby tlačítko držel. Dál se poslouchá střídavě s odpověďmi. */
    private fun zacniHovor() {
        val novy = hovor == null
        if (novy) hovor = Hovor()
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (!poznaKonec) nahravka?.let(::hlidejKonec)
        poznaKonec = true
        popisMikrofon()
        if (novy) hovor?.let(::pokracuj)
    }

    private fun pokracuj(ktery: Hovor) {
        hlavni.postDelayed({
            if (hovor !== ktery) return@postDelayed
            val mluviLuna = prehravac.mluvi || chystaSe > 0
            if (nahravka == null && ktery.kus(pracuje, mluviLuna)) nahravej(sama = true)
            pokracuj(ktery)
        }, 100)
    }

    /** Zahodí i to, co se právě nahrává. */
    private fun ukonciHovor() {
        hovor = null
        if (!volby.nezhasinat) window.clearFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)
        if (nahravka != null) domluveno(false) else popisMikrofon()
    }

    private fun prepsano(odpoved: JSONObject) {
        val prazdne = odpoved.isNull("text")
        if (prazdne) ukazStav("Nic jsem nezaslechla", Ton.KLID)
        if (hovor?.prepsano(prazdne, odpoved.optBoolean("konec")) == false) ukonciHovor()
    }

    private fun domluveno(odeslat: Boolean) {
        val wav = nahravka?.konec()
        nahravka = null
        popisMikrofon()
        prekresliPriZmene()
        if (!odeslat || wav == null) return
        ukazStav("Přepisuji", Ton.PRACUJE)
        hovor?.odeslano()
        if (prilohy.isNotEmpty()) {
            return naPozadi({ it.posliNove("/prepis", wav, "audio/wav") }) { odpoved ->
                if (!odpoved.isNull("text")) odesli(odpoved.getString("text"))
                prepsano(odpoved)
            }
        }
        // 16 kHz po dvou bajtech.
        posliNeboPockej("/nahravka", wav, "audio/wav", "Nahrávka, ${wav.size / 32_000} s", potom = ::prepsano)
    }

    // Párování

    private fun nactiKod() {
        val moznosti = GmsBarcodeScannerOptions.Builder()
            .setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
        val nejde = { chyba: Throwable ->
            Log.w("Luna", "čtečka kódů", chyba)
            ukazStav("Čtečka kódů není připravená, zkuste to za chvíli", Ton.CHYBA)
        }
        runCatching {
            GmsBarcodeScanning.getClient(this, moznosti).startScan()
                .addOnSuccessListener { sparuj(it.rawValue.orEmpty()) }
                .addOnFailureListener(nejde)
        }.onFailure(nejde)
    }

    private fun sparuj(kod: String) {
        val pozvanka = Pozvanka.precti(kod)
            ?: return ukazStav("Tohle není kód od Luny", Ton.CHYBA)
        ukazStav("Páruji…", Ton.PRACUJE)
        prace.execute {
            val vysledek = runCatching { Spojeni.sparuj(pozvanka) }
            hlavni.post {
                if (isDestroyed) return@post
                vysledek.onSuccess {
                    it.uloz(volby.pamet)
                    volby.smazanoDo = 0
                    prejdiNa(spojeniS(it))
                }.onFailure {
                    val proc = if (it is Odmitnuto) it.message.orEmpty() else {
                        "Počítač neodpovídá. Je telefon na stejné Wi‑Fi a povolil Lunu firewall?"
                    }
                    ukazStav(proc, Ton.CHYBA)
                }
            }
        }
    }

    private fun odebran() {
        upozorneni.odpoj()
        prejdiNa(null)
        ukazStav("Telefon už nemá přístup, spárujte ho znovu", Ton.CHYBA)
    }

    private fun prejdiNa(nove: Spojeni?) {
        sledovani?.konec()
        sledovani = null
        spojeni = nove
        otazka = null
        naposledy = 0
        zaznam.clear()
        odeslane.clear()
        if (nove == null) ukazStav("", Ton.KLID) else hledam()
        ukaz()
        sleduj()
    }

    // Vzhled

    /** Při nahrávání se nekreslí, tlačítko by zmizelo pod prstem. */
    override fun prekresliPriZmene() {
        if (nahravka == null) super.prekresliPriZmene()
    }

    override fun ukaz() {
        pripravBarvy()
        val rozepsane = vstup?.text?.toString().orEmpty()
        vstup = null
        stav = popisek("", 14f, barvy.tlumeny).apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        if (spojeni == null) uvod() else hovor(rozepsane)
        ukazStav(hlaseni, ton)
    }

    private fun uvod() {
        val obsah = sloupec().apply { gravity = Gravity.CENTER_VERTICAL }
        kruh = Reaktor(this, barvy)
        obsah.addView(kruh, LayoutParams(dp(150), dp(150)).apply { gravity = Gravity.CENTER_HORIZONTAL })
        obsah.addView(nadpis("Luna", 34f).apply { gravity = Gravity.CENTER }, sirka(4))
        obsah.addView(
            popisek("Mluvte s ní z telefonu", 16f, barvy.tlumeny).apply { gravity = Gravity.CENTER },
            sirka(2),
        )
        val postup = sloupec().apply {
            background = pozadi(barvy.karta, 22)
            setPadding(dp(16), dp(6), dp(16), dp(16))
        }
        listOf(
            "Buďte s telefonem na stejné Wi‑Fi jako počítač.",
            "Řekněte u počítače „spáruj telefon“, nebo to zvolte v okně Luny na záložce Přehled.",
            "Načtěte kód z obrazovky.",
        ).forEachIndexed { i, krok ->
            postup.addView(
                LinearLayout(this).apply {
                    addView(
                        popisek("${i + 1}", 14f, barvy.zare).apply {
                            gravity = Gravity.CENTER
                            setLineSpacing(0f, 1f)
                            background = pozadi(pruhledna(barvy.zare, 0.16f), 14)
                        },
                        LayoutParams(dp(28), dp(28)),
                    )
                    addView(
                        popisek(krok, 16f, barvy.text),
                        LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(12) },
                    )
                },
                sirka(10),
            )
        }
        obsah.addView(postup, sirka(24))
        obsah.addView(tlacitko("Načíst kód", barvy.zare) { nactiKod() }, sirka(20))
        obsah.addView(stav.apply { gravity = Gravity.CENTER }, sirka(14))
        odsad(
            ScrollView(this).apply {
                isFillViewport = true
                addView(obsah)
            },
        )
    }

    private fun hovor(rozepsane: String) {
        val obsah = sloupec()
        obsah.addView(hlavicka())

        rozhovor = sloupec().apply { setPadding(0, 0, 0, dp(8)) }
        posuvnik = ScrollView(this).apply {
            isFillViewport = true
            isVerticalScrollBarEnabled = false
            isVerticalFadingEdgeEnabled = true
            setFadingEdgeLength(dp(20))
            addView(rozhovor)
        }
        obsah.addView(posuvnik, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))

        karta = sloupec().apply {
            setPadding(dp(16), dp(14), dp(16), dp(14))
            visibility = View.GONE
        }
        obsah.addView(karta, sirka(8))

        mikrofon = mikrofon()
        bezici = sloupec()
        obsah.addView(bezici, sirka(0))
        ukazPrace()
        cekajici = sloupec()
        obsah.addView(cekajici, sirka(0))
        ukazFrontu()
        prilozeno = sloupec()
        obsah.addView(prilozeno, sirka(0))
        ukazPrilohy()
        val radek = LinearLayout(this).apply {
            gravity = Gravity.CENTER_VERTICAL
            addView(psani(rozepsane), LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        }
        obsah.addView(radek, sirka(8))
        if (nalezato()) {
            radek.addView(mikrofon, LayoutParams(dp(72), dp(72)).apply { leftMargin = dp(8) })
        } else {
            obsah.addView(mikrofon, sirka(4))
        }
        konecHovoru = popisek("Ukončit rozhovor", 15f, barvy.zare).apply {
            gravity = Gravity.CENTER
            minHeight = dp(48)
            isClickable = true
            setOnClickListener { ukonciHovor() }
        }
        obsah.addView(konecHovoru, sirka(0))
        popisMikrofon()

        if (zaznam.isEmpty()) napoveda() else zaznam.forEachIndexed { i, zprava -> bublina(zprava, zaznam.getOrNull(i - 1)) }
        otazka?.let(::ukazOtazku)
        odsad(obsah) { okraje ->
            // S klávesnicí by na rozhovor nezbylo místo.
            if (nahravka == null) mikrofon.visibility = viditelne(!okraje.isVisible(WindowInsets.Type.ime()))
        }
    }

    private fun hlavicka() = LinearLayout(this).apply {
        gravity = Gravity.CENTER_VERTICAL
        kruh = Reaktor(context, barvy)
        addView(kruh, LayoutParams(dp(44), dp(44)))
        addView(
            sloupec().apply {
                addView(nadpis("Luna", 18f))
                addView(stav)
            },
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(10) },
        )
        addView(hlasitost())
        addView(ikona(R.drawable.plan, "Plán", barvy.tlumeny) { startActivity(Intent(context, PlanActivity::class.java)) })
        addView(ikona(R.drawable.nastaveni, "Nastavení", barvy.tlumeny) {
            startActivity(Intent(context, NastaveniActivity::class.java).putExtra(NASTAVENI_NAPOSLEDY, naposledy))
        })
    }

    private fun hlasitost(): View {
        val tlacitko = ikona(R.drawable.hlas, "", barvy.zare) {}
        fun popis() {
            tlacitko.setImageResource(if (volby.nahlas) R.drawable.hlas else R.drawable.ticho)
            tlacitko.imageTintList = ColorStateList.valueOf(if (volby.nahlas) barvy.zare else barvy.tlumeny)
            tlacitko.contentDescription = if (volby.nahlas) "Vypnout hlas" else "Zapnout hlas"
        }
        popis()
        tlacitko.setOnClickListener {
            volby.nahlas = !volby.nahlas
            if (!volby.nahlas) ticho()
            popis()
        }
        return tlacitko
    }

    private fun psani(rozepsane: String) = LinearLayout(this).apply {
        gravity = Gravity.BOTTOM
        background = pozadi(barvy.karta, 26, barvy.linka)
        val pole = EditText(context).apply {
            hint = "Napište Luně"
            setText(rozepsane)
            textSize = 16f * volby.pismo
            setTextColor(barvy.text)
            setHintTextColor(barvy.tlumeny)
            maxLines = 4
            minHeight = dp(52)
            gravity = Gravity.CENTER_VERTICAL
            imeOptions = EditorInfo.IME_ACTION_SEND
            inputType = EditorInfo.TYPE_CLASS_TEXT or EditorInfo.TYPE_TEXT_FLAG_CAP_SENTENCES
            background = null
            setPadding(dp(4), dp(12), dp(4), dp(12))
            // Obrázky z klávesnice a vložené podržením pole.
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                setOnReceiveContentListener(arrayOf("image/*")) { _, co ->
                    val obrazky = adresy(co.clip)
                    if (obrazky.isNotEmpty()) pridejFotky(obrazky)
                    // Co se nevrátí, to už do pole nikdo nevloží.
                    co.takeIf { obrazky.isEmpty() }
                }
            }
            setOnEditorActionListener { _, akce, _ -> (akce == EditorInfo.IME_ACTION_SEND).also { if (it) odesliText() } }
        }
        vstup = pole
        addView(
            ikona(R.drawable.plus, "Přidat fotku, soubor, text nebo odkaz", barvy.tlumeny) { pridat() },
            LayoutParams(dp(48), dp(48)).apply { setMargins(dp(3), 0, 0, dp(2)) },
        )
        addView(pole, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        addView(
            ikona(R.drawable.poslat, "Poslat", barvy.zare) { odesliText() },
            LayoutParams(dp(48), dp(48)).apply { setMargins(0, 0, dp(3), dp(2)) },
        )
    }

    @SuppressLint("ClickableViewAccessibility") // Klepnutí ze čtečky obrazovky řeší OnClickListener.
    private fun mikrofon() = sloupec().apply {
        gravity = Gravity.CENTER_HORIZONTAL
        mikrofonKruh = Reaktor(context, barvy, R.drawable.mikrofon).apply { hlasitost = { nahravka?.hlasitost ?: 0f } }
        mikrofonPopis = popisek("", 14f, barvy.tlumeny).apply { visibility = viditelne(!nalezato()) }
        val velikost = dp(if (nalezato()) 72 else 116)
        addView(mikrofonKruh, LayoutParams(velikost, velikost))
        addView(mikrofonPopis, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
        accessibilityDelegate = object : View.AccessibilityDelegate() {
            override fun onInitializeAccessibilityNodeInfo(host: View, info: AccessibilityNodeInfo) {
                super.onInitializeAccessibilityNodeInfo(host, info)
                info.className = Button::class.java.name
            }
        }
        setOnClickListener { if (nahravka == null) nahravej() else domluveno(true) }
        var nahravalo = false
        setOnTouchListener { _, dotek ->
            when (dotek.actionMasked) {
                MotionEvent.ACTION_DOWN -> {
                    nahravalo = nahravka != null
                    if (!nahravalo) nahravej()
                }
                MotionEvent.ACTION_UP -> {
                    // Zapnutí mikrofonu chvíli trvá, rozhoduje čas dotyku a ne čas, kdy sem dojde.
                    val drzel = dotek.eventTime - dotek.downTime > STISK_MS
                    when {
                        nahravka == null -> Unit
                        nahravalo || drzel -> domluveno(true)
                        volby.hovor -> zacniHovor()
                    }
                }
                MotionEvent.ACTION_CANCEL -> if (nahravka != null) domluveno(false)
            }
            true
        }
    }

    private fun popisMikrofon() {
        // Před spárováním tlačítko není.
        if (!::konecHovoru.isInitialized) return
        val posloucha = nahravka != null
        val popis = when {
            !posloucha && hovor != null -> "Až odpovím, budu zase poslouchat"
            !posloucha && volby.hovor -> "Podržte a mluvte, ťuknutím začnete rozhovor"
            !posloucha -> "Podržte a mluvte"
            poznaKonec -> "Poslouchám… konec věty poznám"
            else -> "Poslouchám… pusťte nebo ťukněte"
        }
        mikrofonPopis.text = popis
        mikrofonPopis.setTextColor(if (posloucha) barvy.pozor else barvy.tlumeny)
        mikrofon.contentDescription = popis
        konecHovoru.visibility = viditelne(hovor != null)
        mikrofonKruh.stav = if (posloucha) Reaktor.Stav.POSLOUCHA else Reaktor.Stav.KLID
    }

    private fun viditelne(ano: Boolean) = if (ano) View.VISIBLE else View.GONE

    private fun zavibruj(kde: View, jak: Int = HapticFeedbackConstants.LONG_PRESS) {
        if (volby.vibrace) kde.performHapticFeedback(jak)
    }

    private fun odesliText() {
        val text = vstup?.text.toString().trim()
        // Dlouhý vložený text je materiál, ne povel.
        if (text.length > 1500) {
            if (prilozText(text)) vstup?.text?.clear()
            return
        }
        if (text.isNotEmpty() || prilohy.isNotEmpty()) odesli(text)
    }

    private fun odesli(text: String) {
        ticho()
        if (prilohy.isNotEmpty()) return odesliPrilohy(text)
        val telo = JSONObject().put("text", text).toString().toByteArray()
        // Nepovedené odeslání text ve vstupu nechá.
        posliNeboPockej("/rekni", telo, "application/json", text, prevzato = { smazVstup(text) })
    }

    private fun odesliPrilohy(text: String) {
        val poslane = prilohy.toList()
        ukazStav("Odesílám", Ton.PRACUJE)
        val popis = listOf(text, "příloh: ${poslane.size}").filter { it.isNotEmpty() }.joinToString(", ")
        posliNeboPockej("/prilohy", zprava(text, poslane), "application/json", popis, prevzato = {
            smazVstup(text)
            prilohy.removeAll(poslane)
            ukazPrilohy()
        })
        // Potvrzení může přijít dřív než odpověď na odeslání.
        val nahledy = poslane.filterIsInstance<Priloha.Fotka>().map { it.nahled }
        if (nahledy.isNotEmpty()) {
            odeslane.clear()
            odeslane += nahledy
        }
    }

    private fun smazVstup(text: String) {
        vstup?.run { if (this.text.toString().trim() == text) this.text.clear() }
    }

    /** Práce, které na počítači běží. Tlačítko nesmí zmizet pod prstem, tak se mění jen text. */
    private fun ukazPrace() {
        if (!::bezici.isInitialized) return
        val ukazane = (0 until bezici.childCount).map { bezici.getChildAt(it).tag }
        if (ukazane != bezi.map { it.id }) {
            bezici.removeAllViews()
            bezi.forEach { prace ->
                val radek = LinearLayout(this).apply {
                    tag = prace.id
                    gravity = Gravity.CENTER_VERTICAL
                    background = pozadi(barvy.karta, 16, barvy.linka)
                    setPadding(dp(14), dp(4), dp(4), dp(4))
                    addView(
                        sloupec().apply {
                            addView(popisek("", 15f, barvy.text).apply { maxLines = 2; ellipsize = TextUtils.TruncateAt.END })
                            addView(popisek("", 12f, barvy.tlumeny))
                        },
                        LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f),
                    )
                    addView(ikona(R.drawable.zavrit, "Zastavit: ${prace.text}", barvy.tlumeny) {
                        posli("/zastav", JSONObject().put("id", prace.id))
                    })
                }
                bezici.addView(radek, sirka(8))
            }
        }
        bezi.forEachIndexed { i, prace ->
            val popisky = (bezici.getChildAt(i) as LinearLayout).getChildAt(0) as LinearLayout
            (popisky.getChildAt(0) as TextView).text = prace.text
            (popisky.getChildAt(1) as TextView).text = prace.postup.ifEmpty { "Pracuji na tom" }
        }
        bezici.visibility = viditelne(bezi.isNotEmpty())
    }

    /** Co čeká na spojení. O starší zprávě rozhodne uživatel, zahodit jde každá. */
    private fun ukazFrontu() {
        if (spojeni == null) return
        cekajici.removeAllViews()
        val ted = System.currentTimeMillis()
        fronta.vse().forEach { zprava ->
            val cas = if (DateUtils.isToday(zprava.id)) {
                DateFormat.getTimeInstance(DateFormat.SHORT).format(zprava.id)
            } else {
                DateFormat.getDateTimeInstance(DateFormat.MEDIUM, DateFormat.SHORT).format(zprava.id)
            }
            val sama = zprava.sama(ted)
            val stav = when {
                sama -> "Odejde, až se Luna ozve"
                zprava.jista -> "Z $cas, ještě to platí?"
                else -> "Z $cas, možná už dorazila. Poslat znovu?"
            }
            val radek = LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                background = pozadi(barvy.karta, 16, if (sama) barvy.linka else barvy.pozor)
                setPadding(dp(14), dp(4), dp(4), dp(4))
                addView(
                    sloupec().apply {
                        addView(popisek(zprava.popis, 15f, barvy.text).apply { maxLines = 2; ellipsize = TextUtils.TruncateAt.END })
                        addView(popisek(stav, 12f, if (sama) barvy.tlumeny else barvy.pozor))
                    },
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f),
                )
                if (!sama) addView(ikona(R.drawable.poslat, "Poslat čekající zprávu", barvy.zare) { posliFrontu(zprava.id) })
                addView(ikona(R.drawable.zavrit, "Zahodit čekající zprávu", barvy.tlumeny) {
                    fronta.zahod(zprava.id)
                    ukazFrontu()
                })
            }
            cekajici.addView(radek, sirka(8))
        }
        cekajici.visibility = viditelne(cekajici.childCount > 0)
    }

    // Přílohy

    private fun pridat() = nabidka(
        listOf(
            "Vyfotit" to ::vyfot,
            "Vybrat fotky" to ::vyberFotky,
            "Vybrat soubor" to ::vyberSoubor,
            "Vložit zkopírované" to ::vlozZeSchranky,
        ),
    )

    private fun souborFotky() = File(File(cacheDir, "fotka").apply { mkdirs() }, "fotka.jpg")

    private fun vyfot() {
        val kam = FileProvider.getUriForFile(this, "$packageName.fotka", souborFotky())
        val fotak = Intent(MediaStore.ACTION_IMAGE_CAPTURE).putExtra(MediaStore.EXTRA_OUTPUT, kam).apply {
            clipData = ClipData.newRawUri("", kam)
            addFlags(Intent.FLAG_GRANT_WRITE_URI_PERMISSION or Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        spustPro(fotak, VYFOTIT, "Fotoaparát se otevřít nedá")
    }

    /** Výběr fotek patří telefonu, aplikace vidí jen ty vybrané a povolení nepotřebuje. */
    private fun vyberFotky() {
        val vyber = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            Intent(MediaStore.ACTION_PICK_IMAGES).setType("image/*").putExtra(MediaStore.EXTRA_PICK_IMAGES_MAX, NEJVIC_FOTEK)
        } else {
            Intent(Intent.ACTION_GET_CONTENT).setType("image/*").addCategory(Intent.CATEGORY_OPENABLE)
                .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true)
        }
        spustPro(vyber, VYBRAT, "Fotky se vybrat nedají")
    }

    private fun vyberSoubor() = spustPro(
        Intent(Intent.ACTION_GET_CONTENT).setType("*/*").addCategory(Intent.CATEGORY_OPENABLE)
            .putExtra(Intent.EXTRA_ALLOW_MULTIPLE, true),
        VYBRAT_SOUBOR,
        "Soubor se vybrat nedá",
    )

    private fun spustPro(co: Intent, kod: Int, jinak: String) = try {
        startActivityForResult(co, kod)
    } catch (_: ActivityNotFoundException) {
        ukazStav(jinak, Ton.CHYBA)
    } catch (_: SecurityException) {
        ukazStav(jinak, Ton.CHYBA)
    }

    override fun onActivityResult(kod: Int, vysledek: Int, data: Intent?) {
        super.onActivityResult(kod, vysledek, data)
        if (vysledek != RESULT_OK) return
        when (kod) {
            VYFOTIT -> pridejFotky(listOf(FileProvider.getUriForFile(this, "$packageName.fotka", souborFotky()))) {
                souborFotky().delete()
            }
            VYBRAT, VYBRAT_SOUBOR -> pridejSoubory(data?.clipData?.let(::adresy) ?: listOfNotNull(data?.data))
        }
    }

    private fun adresy(co: ClipData) = (0 until co.itemCount).mapNotNull { co.getItemAt(it).uri }

    private fun vlozZeSchranky() {
        val schranka = getSystemService(ClipboardManager::class.java).primaryClip
        val obrazky = schranka?.let(::adresy).orEmpty().filter { contentResolver.getType(it)?.startsWith("image/") == true }
        val text = schranka?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.coerceToText(this)?.toString().orEmpty()
        when {
            obrazky.isNotEmpty() -> pridejFotky(obrazky)
            text.isNotBlank() -> prilozText(text)
            else -> ukazStav("Zkopírovaného nic nemáte", Ton.CHYBA)
        }
    }

    /** Text, fotky nebo soubory z tlačítka „Sdílet“ v jiné aplikaci. Čekají, co s nimi uživatel bude chtít. */
    private fun prevezmi(co: Intent) {
        if (co.flags and Intent.FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY != 0) return
        val soubory = when (co.action) {
            Intent.ACTION_SEND -> listOfNotNull(adresaSouboru(co))
            Intent.ACTION_SEND_MULTIPLE -> adresySouboru(co)
            else -> return
        }
        val text = co.getStringExtra(Intent.EXTRA_TEXT).orEmpty()
        co.action = null
        if (spojeni == null) return ukazStav("Nejdřív telefon spárujte s počítačem", Ton.CHYBA)
        if (soubory.isNotEmpty()) pridejSoubory(soubory)
        if (text.isNotBlank()) prilozText(text)
    }

    @Suppress("DEPRECATION") // Nová podoba je až od Androidu 13.
    private fun adresaSouboru(co: Intent) = co.getParcelableExtra<Uri>(Intent.EXTRA_STREAM)

    @Suppress("DEPRECATION")
    private fun adresySouboru(co: Intent) = co.getParcelableArrayListExtra<Uri>(Intent.EXTRA_STREAM).orEmpty()

    private fun prilozText(text: String): Boolean {
        if (text.length > NEJDELSI_TEXT) {
            ukazStav("Text je moc dlouhý", Ton.CHYBA)
            return false
        }
        prilohy.removeAll { it is Priloha.Text }
        prilohy += Priloha.Text(text.trim())
        ukazPrilohy()
        return true
    }

    private fun pridejFotky(kde: List<Uri>, potom: () -> Unit = {}) {
        thread(name = "fotky") {
            val nove = kde.take(NEJVIC_FOTEK).map { runCatching { nactiFotku(contentResolver, it) } }
            potom()
            hlavni.post {
                if (isDestroyed) return@post
                val misto = NEJVIC_FOTEK - prilohy.count { it is Priloha.Fotka }
                val dobre = nove.mapNotNull { it.getOrNull() }
                prilohy += dobre.take(misto)
                ukazPrilohy()
                if (nove.any { it.isFailure }) ukazStav("Fotku se nepodařilo otevřít", Ton.CHYBA)
                if (dobre.size > misto || kde.size > NEJVIC_FOTEK) ukazStav("Najednou pošlu nejvýš $NEJVIC_FOTEK fotky", Ton.CHYBA)
            }
        }
    }

    /** Obrázky mezi soubory se přidají jako fotky, zmenšené a s náhledem. */
    private fun pridejSoubory(kde: List<Uri>) {
        val (fotky, ostatni) = kde.partition { contentResolver.getType(it)?.startsWith("image/") == true }
        if (fotky.isNotEmpty()) pridejFotky(fotky)
        if (ostatni.isEmpty()) return
        val uzJe = prilohy.filterIsInstance<Priloha.Soubor>()
        val misto = NEJVIC_SOUBORU - uzJe.size
        thread(name = "soubory") {
            var zbyva = NEJVETSI_SOUBORY - uzJe.sumOf { it.data.size }
            val nove = ostatni.take(misto).map { adresa ->
                runCatching { nactiSoubor(contentResolver, adresa, zbyva).also { zbyva -= it.data.size } }
            }
            hlavni.post {
                if (isDestroyed) return@post
                prilohy += nove.mapNotNull { it.getOrNull() }
                ukazPrilohy()
                val chyby = nove.mapNotNull { it.exceptionOrNull() }
                chyby.forEach { Log.w("Luna", "soubor", it) }
                when {
                    chyby.any { it is PrilisVelky } -> ukazStav("Soubory smí mít dohromady nejvýš 20 MB", Ton.CHYBA)
                    chyby.isNotEmpty() -> ukazStav("Soubor se nepodařilo otevřít", Ton.CHYBA)
                    ostatni.size > misto -> ukazStav("Najednou pošlu nejvýš $NEJVIC_SOUBORU soubory", Ton.CHYBA)
                }
            }
        }
    }

    /** Co se pošle s další větou, a návrhy, co s tím. */
    private fun ukazPrilohy() {
        if (spojeni == null) return
        prilozeno.removeAllViews()
        prilozeno.visibility = viditelne(prilohy.isNotEmpty())
        vstup?.hint = if (prilohy.isEmpty()) "Napište Luně" else "Co s tím?"
        if (prilohy.isEmpty()) return
        prilozeno.addView(
            posuvny { prilohy.toList().forEach { addView(nahledPrilohy(it), LayoutParams(LayoutParams.WRAP_CONTENT, dp(72)).apply { rightMargin = dp(8) }) } },
            sirka(8),
        )
        prilozeno.addView(
            posuvny {
                napady(prilohy).forEach { napad ->
                    addView(
                        popisek(napad, 14f, barvy.text).apply {
                            gravity = Gravity.CENTER
                            minHeight = dp(48)
                            background = tukaci(barvy.karta, 24, barvy.linka)
                            setPadding(dp(16), dp(6), dp(16), dp(6))
                            setOnClickListener { odesli(napad) }
                        },
                        LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply { rightMargin = dp(8) },
                    )
                }
            },
            sirka(8),
        )
        dolu()
    }

    private fun posuvny(obsah: LinearLayout.() -> Unit) = HorizontalScrollView(this).apply {
        isHorizontalScrollBarEnabled = false
        addView(LinearLayout(context).apply(obsah))
    }

    private fun nahledPrilohy(co: Priloha): View {
        val (vzhled, popis) = when (co) {
            is Priloha.Fotka -> obrazek(co.nahled) to "Odebrat fotku"
            is Priloha.Soubor -> stitek("${zkrat(co.jmeno)}\n${velikost(co.data.size)}") to "Odebrat soubor"
            is Priloha.Text -> if (co.odkaz) {
                stitek(co.popis) to "Odebrat odkaz"
            } else {
                stitek("${co.popis}\n${co.text.length} znaků") to "Odebrat text"
            }
        }
        return FrameLayout(this).apply {
            val sirka = if (co is Priloha.Fotka) dp(72) else FrameLayout.LayoutParams.WRAP_CONTENT
            addView(vzhled, FrameLayout.LayoutParams(sirka, dp(72)))
            addView(
                ikona(R.drawable.zavrit, popis, barvy.text) {
                    prilohy.remove(co)
                    ukazPrilohy()
                }.apply {
                    background = tukaci(pruhledna(barvy.pozadi, 0.75f), 24)
                    setPadding(dp(4), dp(4), dp(4), dp(4))
                },
                FrameLayout.LayoutParams(dp(32), dp(32), Gravity.TOP or Gravity.END).apply { setMargins(0, dp(4), dp(4), 0) },
            )
        }
    }

    private fun stitek(text: String) = popisek(text, 14f, barvy.text).apply {
        gravity = Gravity.CENTER_VERTICAL
        maxLines = 2
        background = pozadi(barvy.karta, 16, barvy.linka)
        setPadding(dp(14), dp(8), dp(44), dp(8))
    }

    /** Přípona je na jménu to důležité, zkracuje se prostředek. */
    private fun zkrat(jmeno: String) = if (jmeno.length <= 32) jmeno else "${jmeno.take(18)}…${jmeno.takeLast(12)}"

    private fun obrazek(co: Bitmap) = ImageView(this).apply {
        setImageBitmap(co)
        scaleType = ImageView.ScaleType.CENTER_CROP
        background = pozadi(barvy.karta, 16)
        clipToOutline = true
    }

    /** Než v rozhovoru něco je, poradí, čím začít. */
    private fun napoveda() {
        rozhovor.gravity = Gravity.CENTER
        rozhovor.addView(nadpis("Co pro vás můžu udělat?", 22f).apply { gravity = Gravity.CENTER })
        listOf("Co umíš?", "Co mě dnes čeká?", "Kolik je hodin?").forEach { veta ->
            rozhovor.addView(
                popisek(veta, 16f, barvy.text).apply {
                    gravity = Gravity.CENTER
                    minHeight = dp(48)
                    background = tukaci(barvy.karta, 24, barvy.linka)
                    setPadding(dp(20), dp(10), dp(20), dp(10))
                    setOnClickListener { odesli(veta) }
                },
                LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
                    gravity = Gravity.CENTER_HORIZONTAL
                    topMargin = dp(12)
                },
            )
        }
    }

    private fun pridej(zprava: Zprava, zive: Boolean) {
        if (zaznam.isEmpty()) rozhovor.removeAllViews()
        zaznam += zprava
        val nova = bublina(zprava, zaznam.getOrNull(zaznam.size - 2))
        if (zive) {
            nova.alpha = 0f
            nova.translationY = dp(12).toFloat()
            nova.animate().alpha(1f).translationY(0f).setDuration(180)
        }
        if (zaznam.size > 200) {
            zaznam.removeAt(0)
            rozhovor.removeViewAt(0)
        }
    }

    /** Kdo odpovídá, stačí napsat jednou, i když odpověď přišla po větách. */
    private fun bublina(zprava: Zprava, predchozi: Zprava?): View {
        if (zprava.obrazek != 0L) return platno(zprava)
        val moje = zprava.typ == "vy"
        val oznameni = zprava.typ == "oznameni"
        val vlozeno = when {
            zprava.vlozeno.isEmpty() -> ""
            jeOdkaz(zprava.vlozeno) -> "\n${zprava.vlozeno}"
            else -> "\n„${zprava.vlozeno.take(120)}${if (zprava.vlozeno.length > 120) "…" else ""}“"
        }
        val soubory = zprava.soubory.joinToString("") { "\n📄 $it" }
        // Po novém spuštění už telefon náhledy nemá.
        val fotky = if (zprava.fotek > zprava.nahledy.size) "\n📷 ${zprava.fotek}×" else ""
        val text = (if (oznameni) "⏰ ${zprava.text}" else zprava.text) + vlozeno + soubory + fotky
        val bublina = popisek("", 16f * volby.pismo, barvy.text).apply {
            background = pozadi(if (moje) barvy.moje else barvy.karta, 20, if (oznameni) barvy.pozor else null).apply {
                // Roh u toho, kdo mluví, je ostřejší.
                val velky = dp(20).toFloat()
                val maly = dp(6).toFloat()
                val vlevo = if (moje) velky else maly
                val vpravo = if (moje) maly else velky
                cornerRadii = floatArrayOf(velky, velky, velky, velky, vpravo, vpravo, vlevo, vlevo)
            }
            setPadding(dp(16), dp(10), dp(16), dp(10))
            setTextIsSelectable(true)
            setLinkTextColor(barvy.zare)
            tag = BUBLINA
            if (zprava.kusy.isEmpty()) {
                autoLinkMask = Linkify.WEB_URLS
                this.text = text
            } else {
                // Odkazy určil počítač, hledání v textu by je zahodilo.
                movementMethod = LinkMovementMethod.getInstance()
                this.text = odpoved(zprava)
            }
        }
        val kdo = zprava.kdo.takeIf { it.isNotEmpty() && (predchozi?.typ != zprava.typ || predchozi.kdo != it) }
        val cela = if (kdo != null) sloupec().apply {
            addView(popisek(kdo, 12f * volby.pismo, barvy.tlumeny).apply { setPadding(dp(6), dp(4), 0, dp(4)) })
            addView(bublina, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
        } else if (zprava.nahledy.isEmpty()) bublina else sloupec().apply {
            gravity = Gravity.END
            addView(
                LinearLayout(context).apply {
                    zprava.nahledy.forEach {
                        addView(obrazek(it), LayoutParams(dp(if (zprava.nahledy.size == 1) 160 else 72), dp(if (zprava.nahledy.size == 1) 160 else 72)).apply { leftMargin = dp(6) })
                    }
                },
                LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply { bottomMargin = dp(6) },
            )
            addView(bublina, LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT))
        }
        rozhovor.gravity = Gravity.BOTTOM
        rozhovor.addView(
            cela,
            LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
                gravity = if (moje) Gravity.END else Gravity.START
                if (moje) leftMargin = dp(48) else rightMargin = dp(48)
            },
        )
        dolu()
        return cela
    }

    /** Obrázek od Luny. Stahuje se zvlášť, místo na něj drží prázdná karta. */
    private fun platno(zprava: Zprava): View {
        val obraz = ImageView(this).apply {
            background = pozadi(barvy.karta, 20)
            clipToOutline = true
            adjustViewBounds = true
            minimumHeight = dp(160)
            contentDescription = "Stahuji obrázek: ${zprava.text}"
        }
        rozhovor.gravity = Gravity.BOTTOM
        rozhovor.addView(
            obraz,
            LayoutParams(dp(280), LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
                gravity = Gravity.START
            },
        )
        dolu()
        naPozadi({ pres -> obrazky.nacti(zprava.obrazek, pres::obrazek) }) { obrazek ->
            obraz.setImageBitmap(obrazek)
            obraz.contentDescription = "Obrázek: ${zprava.text}"
            obraz.setOnClickListener { zvetsi(zprava, obrazek) }
            dolu()
        }
        return obraz
    }

    private fun zvetsi(zprava: Zprava, obrazek: Bitmap) {
        prohlizec(this, obrazek, zprava.text) { okno ->
            fun tukatko(text: String, akce: () -> Unit) = tlacitko(text, barvy.karta) {
                okno.dismiss()
                akce()
            }
            LinearLayout(this).apply {
                setPadding(dp(12), dp(12), dp(12), dp(12))
                listOf(
                    tukatko("Zavřít") {},
                    tukatko("Uložit") { ulozObrazek(zprava) },
                    tukatko("Sdílet") { sdilejObrazek(zprava) },
                ).forEachIndexed { i, co ->
                    addView(co, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { if (i > 0) leftMargin = dp(8) })
                }
            }
        }
    }

    private fun ulozObrazek(zprava: Zprava) = thread(name = "ulozeni") {
        val slo = runCatching { obrazky.uloz(zprava.obrazek, zprava.text) }.isSuccess
        val rekni = if (slo) "Uloženo do Obrázky/Luna" else "Obrázek se nepodařilo uložit"
        hlavni.post { if (!isDestroyed) Toast.makeText(this, rekni, Toast.LENGTH_LONG).show() }
    }

    private fun sdilejObrazek(zprava: Zprava) = try {
        startActivity(obrazky.sdileni(FileProvider.getUriForFile(this, "$packageName.fotka", obrazky.soubor(zprava.obrazek))))
    } catch (_: ActivityNotFoundException) {
        ukazStav("Obrázek nemá kdo převzít", Ton.CHYBA)
    }

    private fun odpoved(zprava: Zprava) = slozOdpoved(zprava.kusy, barvy, ::dp)

    private fun dolu() = posuvnik.post { posuvnik.fullScroll(View.FOCUS_DOWN) }

    private fun ukazOtazku(o: Otazka) {
        val barva = if (o.pevna) barvy.pozor else barvy.zare
        karta.removeAllViews()
        karta.background = pozadi(barvy.karta, 22, barva)
        karta.addView(popisek("Luna potřebuje svolení", 13f, barva))
        karta.addView(popisek(o.text, 17f * volby.pismo, barvy.text), sirka(4))
        if (o.detail != null) {
            karta.addView(
                popisek(o.detail, 14f * volby.pismo, barvy.text).apply {
                    typeface = Typeface.MONOSPACE
                    background = pozadi(barvy.pozadi, 12)
                    setPadding(dp(12), dp(10), dp(12), dp(10))
                    setTextIsSelectable(true)
                },
                sirka(10),
            )
        }
        karta.addView(
            LinearLayout(this).apply {
                addView(tlacitko("Ne", barvy.linka) { odpovez(o.id, false) }, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                addView(
                    tlacitko(if (o.pevna) "Potvrzuji" else "Ano", barva) { odpovez(o.id, true) },
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(10) },
                )
            },
            sirka(12),
        )
        karta.visibility = View.VISIBLE
        dolu()
    }

    private fun odpovez(id: Long, ano: Boolean) {
        ticho()
        odlozOtazku()
        posli("/odpovez", JSONObject().put("id", id).put("ano", ano))
    }

    /** Počítač řekl, na jakých adresách je mimo domov. */
    private fun zapisVenku(venku: String, tunel: String) {
        val pocitac = Pocitac.nacti(volby.pamet) ?: return
        if (pocitac.venku == venku && pocitac.tunel == tunel) return
        pocitac.copy(venku = venku, tunel = tunel).uloz(volby.pamet)
        upozorneni.sleduj(znovu = true)
    }

    private fun odlozOtazku() {
        otazka = null
        karta.visibility = View.GONE
    }

    private fun hledam() = ukazStav("Hledám Lunu v síti…", Ton.MIMO)

    private fun ukazStav(text: String, jaky: Ton) {
        hlaseni = text
        ton = jaky
        // Bez spojení není jisté, co ještě běží. Po připojení to počítač řekne znovu.
        if (jaky == Ton.MIMO && bezi.isNotEmpty()) {
            bezi = emptyList()
            ukazPrace()
        }
        if (!::stav.isInitialized) return
        if (stav.text.toString() != text) stav.text = text
        stav.setTextColor(
            when (jaky) {
                Ton.KLID, Ton.MIMO -> barvy.tlumeny
                Ton.PRACUJE -> barvy.zare
                Ton.CEKA -> barvy.pozor
                Ton.CHYBA -> barvy.chyba
            },
        )
        kruh.stav = when (jaky) {
            Ton.PRACUJE -> Reaktor.Stav.PRACUJE
            Ton.MIMO -> Reaktor.Stav.MIMO
            else -> Reaktor.Stav.KLID
        }
    }

    companion object {
        /** Je rozhovor na obrazovce a ve spojení? Připomínku pak řekne Luna, ne oznámení. */
        @Volatile
        var vepredu = false
            private set

        /** Aplikaci otevřela dlaždice nebo widget, má rovnou poslouchat. */
        var mluvitHned = false
    }
}
