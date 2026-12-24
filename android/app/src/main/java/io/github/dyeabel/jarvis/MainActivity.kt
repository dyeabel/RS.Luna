package io.github.dyeabel.jarvis

import android.Manifest
import android.annotation.SuppressLint
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.graphics.Typeface
import android.media.RingtoneManager
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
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
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.ScrollView
import android.widget.TextView
import com.google.mlkit.vision.barcode.common.Barcode
import com.google.mlkit.vision.codescanner.GmsBarcodeScannerOptions
import com.google.mlkit.vision.codescanner.GmsBarcodeScanning
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/** Kratší stisk tlačítka nahrávání jen zapne, delší trvá do puštění. */
private const val STISK_MS = 400L

/** Co říká stav nahoře: text dostane barvu a kruh vedle něj pohyb. */
private enum class Ton { KLID, MIMO, PRACUJE, CEKA, CHYBA }

private class Zprava(val id: Long, val typ: String, val text: String)

private class Otazka(val id: Long, val text: String, val detail: String?, val pevna: Boolean)

class MainActivity : Obrazovka() {
    private val hlavni = Handler(Looper.getMainLooper())
    private val prace = Executors.newSingleThreadExecutor()
    private val mluvi = Executors.newSingleThreadExecutor()
    private val prehravac = Prehravac { volby.rychlost }

    private var spojeni: Spojeni? = null
    private var sledovani: Sledovani? = null
    private var nahravka: Nahravka? = null
    private var poznaKonec = false
    private var otazka: Otazka? = null
    private var naposledy = 0L

    // Podle tohohle jde obrazovka kdykoli nakreslit znovu, třeba v jiných barvách.
    private val zaznam = mutableListOf<Zprava>()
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
    private var vstup: EditText? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        spojeni = Pocitac.nacti(volby.pamet)?.let(::Spojeni)
        naposledy = volby.smazanoDo
        if (spojeni != null) hledam()
        ukaz()
        // Zkouška v emulátoru nemá kameru. Ve vydané verzi tahle cesta není.
        if (BuildConfig.DEBUG) intent.getStringExtra("kod")?.let(::sparuj)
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
        }
        sleduj()
    }

    override fun onResume() {
        super.onResume()
        if (!mluvitHned) return
        mluvitHned = false
        if (spojeni != null && nahravka == null) nahravej(sama = true)
    }

    override fun onStop() {
        sledovani?.konec()
        sledovani = null
        if (nahravka != null) domluveno(false)
        ticho()
        super.onStop()
    }

    override fun onDestroy() {
        prace.shutdown()
        mluvi.shutdown()
        super.onDestroy()
    }

    // Spojení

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
                        pres.zpravy(naposledy, { otevrene = it; naHlavnim { odlozOtazku() } }) { zprava ->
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
                when (zprava.optString("stav")) {
                    "pracuji" -> ukazStav(text.ifEmpty { "Pracuji" }, Ton.PRACUJE)
                    "ceka" -> ukazStav("Čeká na vaši odpověď", Ton.CEKA)
                    "chyba" -> ukazStav(text, Ton.CHYBA)
                    else -> ukazStav("Připojeno", Ton.KLID)
                }
            }
            "plan" -> {
                upozorneni.prijmi(zprava, naZive = true)
                nabidniUpozorneni()
            }
            "vyrizeno" -> if (id == otazka?.id) odlozOtazku()
            "otazka" -> {
                val detail = zprava.takeUnless { it.isNull("detail") }?.optString("detail")
                otazka = Otazka(id, text, detail, zprava.optBoolean("pevne")).also(::ukazOtazku)
                zavibruj(karta)
                // Než na otázku dojde řada, může ji uživatel vyřídit.
                if (nahlas) rekni(id) { otazka?.id == id }
            }
            "vy", "jarvis", "oznameni" -> if (id > naposledy) {
                naposledy = id
                val typ = zprava.optString("typ")
                pridej(Zprava(id, typ, text), nahlas)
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
            "Telefon vám je může ohlásit, i když Jarvise zrovna nemáte otevřeného nebo nejste doma. " +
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
                        else -> ukazStav("Neodesláno, Jarvis není v síti", Ton.CHYBA)
                    }
                }
            }
        }
    }

    // Hlas

    /** Přečte zprávu, až dozní ty před ní. */
    private fun rekni(id: Long, plati: () -> Boolean = { true }) {
        val pres = spojeni ?: return
        if (!volby.nahlas || nahravka != null) return
        val umlceno = prehravac.umlceno
        mluvi.execute {
            // Další věty se stahují, zatímco první už hraje.
            var veta = 0
            var vet = 1
            while (veta < vet && umlceno == prehravac.umlceno) {
                // Hlas může být u počítače vypnutý. Text je na obrazovce tak jako tak.
                val zvuk = runCatching { pres.zvuk(id, veta) }.getOrNull() ?: return@execute
                vet = zvuk.vet
                veta++
                hlavni.post {
                    if (umlceno == prehravac.umlceno && sledovani != null) prehravac.prehraj(zvuk.wav, plati)
                }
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
            Nahravka()
        } catch (_: IllegalStateException) {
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
                    domluveno(false)
                    ukazStav("Nic jsem nezaslechl", Ton.KLID)
                }
            }
        }, 100)
    }

    /** Google Play chce vysvětlení dřív, než se systém zeptá na povolení. */
    private fun vysvetliMikrofon() {
        dotaz(
            "Mikrofon pro mluvení s Jarvisem",
            "Aplikace nahrává, jen když držíte tlačítko nebo jste ho ťuknutím zapnuli. " +
                "Nahrávka jde šifrovaně rovnou do vašeho počítače, kde se přepíše na text a smaže. " +
                "Nikomu dalšímu se neposílá.",
            "Pokračovat",
            "Teď ne",
        ) { requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1) }
    }

    private fun domluveno(odeslat: Boolean) {
        val wav = nahravka?.konec()
        nahravka = null
        popisMikrofon()
        prekresliPriZmene()
        if (!odeslat || wav == null) return
        ukazStav("Přepisuji", Ton.PRACUJE)
        naPozadi({ it.posli("/nahravka", wav, "audio/wav") }) { odpoved ->
            if (odpoved.isNull("text")) ukazStav("Nic jsem nezaslechl", Ton.KLID)
        }
    }

    // Párování

    private fun nactiKod() {
        val moznosti = GmsBarcodeScannerOptions.Builder()
            .setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
        val nejde = { chyba: Throwable ->
            Log.w("Jarvis", "čtečka kódů", chyba)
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
            ?: return ukazStav("Tohle není kód od Jarvise", Ton.CHYBA)
        ukazStav("Páruji…", Ton.PRACUJE)
        prace.execute {
            val vysledek = runCatching { Spojeni.sparuj(pozvanka) }
            hlavni.post {
                if (isDestroyed) return@post
                vysledek.onSuccess {
                    it.uloz(volby.pamet)
                    volby.smazanoDo = 0
                    prejdiNa(Spojeni(it))
                }.onFailure {
                    val proc = if (it is Odmitnuto) it.message.orEmpty() else {
                        "Počítač neodpovídá. Je telefon na stejné Wi‑Fi a povolil Jarvise firewall?"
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
        obsah.addView(nadpis("Jarvis", 34f).apply { gravity = Gravity.CENTER }, sirka(4))
        obsah.addView(
            popisek("Mluvte s ním z domácí Wi‑Fi", 16f, barvy.tlumeny).apply { gravity = Gravity.CENTER },
            sirka(2),
        )
        val postup = sloupec().apply {
            background = pozadi(barvy.karta, 22)
            setPadding(dp(16), dp(6), dp(16), dp(16))
        }
        listOf(
            "Buďte s telefonem na stejné Wi‑Fi jako počítač.",
            "Řekněte u počítače „spáruj telefon“, nebo to zvolte v okně Jarvise na záložce Přehled.",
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

        if (zaznam.isEmpty()) napoveda() else zaznam.forEach { bublina(it) }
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
                addView(nadpis("Jarvis", 18f))
                addView(stav)
            },
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(10) },
        )
        addView(hlasitost())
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
            hint = "Napište Jarvisovi"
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
            setPadding(dp(18), dp(12), dp(4), dp(12))
            setOnEditorActionListener { _, akce, _ -> (akce == EditorInfo.IME_ACTION_SEND).also { if (it) odesliText() } }
        }
        vstup = pole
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
        var stisknuto = 0L
        setOnTouchListener { _, dotek ->
            when (dotek.actionMasked) {
                MotionEvent.ACTION_DOWN -> if (nahravka == null) {
                    stisknuto = SystemClock.uptimeMillis()
                    nahravej()
                } else {
                    stisknuto = 0
                }
                MotionEvent.ACTION_UP ->
                    if (nahravka != null && SystemClock.uptimeMillis() - stisknuto > STISK_MS) domluveno(true)
                MotionEvent.ACTION_CANCEL -> if (nahravka != null) domluveno(false)
            }
            true
        }
        popisMikrofon(this)
    }

    private fun popisMikrofon(tlacitko: View = mikrofon) {
        val posloucha = nahravka != null
        val popis = when {
            !posloucha -> "Podržte a mluvte"
            poznaKonec -> "Poslouchám… konec věty poznám"
            else -> "Poslouchám… pusťte nebo ťukněte"
        }
        mikrofonPopis.text = popis
        mikrofonPopis.setTextColor(if (posloucha) barvy.pozor else barvy.tlumeny)
        tlacitko.contentDescription = popis
        mikrofonKruh.stav = if (posloucha) Reaktor.Stav.POSLOUCHA else Reaktor.Stav.KLID
    }

    private fun viditelne(ano: Boolean) = if (ano) View.VISIBLE else View.GONE

    private fun zavibruj(kde: View, jak: Int = HapticFeedbackConstants.LONG_PRESS) {
        if (volby.vibrace) kde.performHapticFeedback(jak)
    }

    private fun odesliText() {
        val text = vstup?.text.toString().trim()
        if (text.isNotEmpty()) odesli(text)
    }

    private fun odesli(text: String) {
        ticho()
        naPozadi({ it.posli("/rekni", JSONObject().put("text", text)) }) {
            // Nepovedené odeslání text ve vstupu nechá.
            vstup?.run { if (this.text.toString().trim() == text) this.text.clear() }
        }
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
        val nova = bublina(zprava)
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

    private fun bublina(zprava: Zprava): View {
        val moje = zprava.typ == "vy"
        val oznameni = zprava.typ == "oznameni"
        val text = if (oznameni) "⏰ ${zprava.text}" else zprava.text
        val bublina = popisek(text, 16f * volby.pismo, barvy.text).apply {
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
        }
        rozhovor.gravity = Gravity.BOTTOM
        rozhovor.addView(
            bublina,
            LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
                gravity = if (moje) Gravity.END else Gravity.START
                if (moje) leftMargin = dp(48) else rightMargin = dp(48)
            },
        )
        dolu()
        return bublina
    }

    private fun dolu() = posuvnik.post { posuvnik.fullScroll(View.FOCUS_DOWN) }

    private fun ukazOtazku(o: Otazka) {
        val barva = if (o.pevna) barvy.pozor else barvy.zare
        karta.removeAllViews()
        karta.background = pozadi(barvy.karta, 22, barva)
        karta.addView(popisek("Jarvis potřebuje svolení", 13f, barva))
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

    private fun odlozOtazku() {
        otazka = null
        karta.visibility = View.GONE
    }

    private fun hledam() = ukazStav("Hledám Jarvise v síti…", Ton.MIMO)

    private fun ukazStav(text: String, jaky: Ton) {
        hlaseni = text
        ton = jaky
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
        /** Je rozhovor na obrazovce a ve spojení? Připomínku pak řekne Jarvis, ne oznámení. */
        @Volatile
        var vepredu = false
            private set

        /** Aplikaci otevřela dlaždice nebo widget, má rovnou poslouchat. */
        var mluvitHned = false
    }
}
