package io.github.dyeabel.jarvis

import android.Manifest
import android.annotation.SuppressLint
import android.app.Activity
import android.app.AlertDialog
import android.content.Context
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Typeface
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.RippleDrawable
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

class MainActivity : Activity() {
    private val hlavni = Handler(Looper.getMainLooper())
    private val prace = Executors.newSingleThreadExecutor()
    private val mluvi = Executors.newSingleThreadExecutor()
    private val prehravac = Prehravac()
    private val pamet by lazy { getSharedPreferences("jarvis", Context.MODE_PRIVATE) }

    private var spojeni: Spojeni? = null
    private var sledovani: Sledovani? = null
    private var nahravka: Nahravka? = null
    private var otazka = 0L
    private var naposledy = 0L

    private lateinit var stav: TextView
    private lateinit var hlas: TextView
    private lateinit var rozhovor: LinearLayout
    private lateinit var posuvnik: ScrollView
    private lateinit var karta: LinearLayout
    private lateinit var vstup: EditText
    private lateinit var mikrofon: Button

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        spojeni = Pocitac.nacti(pamet)?.let(::Spojeni)
        ukaz()
        // Zkouška v emulátoru nemá kameru. Ve vydané verzi tahle cesta není.
        if (BuildConfig.DEBUG) intent.getStringExtra("kod")?.let(::sparuj)
    }

    override fun onStart() {
        super.onStart()
        sleduj()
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
                        pres.zpravy(naposledy, { otevrene = it; naHlavnim { odlozOtazku(otazka) } }) { zprava ->
                            val nahlas = zive
                            if (zprava.optString("typ") == "stav") zive = true
                            naHlavnim { prijmi(zprava, nahlas) }
                        }
                    } catch (e: Odmitnuto) {
                        if (e.stav == 401) return@thread naHlavnim { odebran() }
                        naHlavnim { ukazStav(e.message.orEmpty(), R.color.chyba) }
                    } catch (_: IOException) {
                        naHlavnim { ukazStav("Hledám Jarvise v síti…", R.color.tlumeny) }
                    }
                    if (bezi) SystemClock.sleep(2_000)
                }
            }
        }

        private fun naHlavnim(co: () -> Unit) {
            hlavni.post { if (bezi) co() }
        }

        fun konec() {
            bezi = false
            // Zavření spojení čeká na síť, na hlavní vlákno nepatří.
            thread { otevrene?.disconnect() }
        }
    }

    private fun prijmi(zprava: JSONObject, nahlas: Boolean) {
        val id = zprava.optLong("id")
        val text = zprava.optString("text")
        when (zprava.optString("typ")) {
            "stav" -> when (zprava.optString("stav")) {
                "pracuji" -> ukazStav(text.ifEmpty { "Pracuji" }, R.color.zare)
                "ceka" -> ukazStav("Čeká na vaši odpověď", R.color.pozor)
                "chyba" -> ukazStav(text, R.color.chyba)
                else -> ukazStav("Připojeno", R.color.tlumeny)
            }
            "vyrizeno" -> odlozOtazku(id)
            "otazka" -> {
                zeptejSe(id, text, zprava.takeUnless { it.isNull("detail") }?.optString("detail"), zprava.optBoolean("pevne"))
                if (nahlas) rekni(id)
            }
            "vy", "jarvis", "oznameni" -> if (id > naposledy) {
                naposledy = id
                val typ = zprava.optString("typ")
                bublina(text, typ)
                if (typ == "jarvis" && nahlas) rekni(id)
                if (typ == "oznameni") rozhovor.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
            }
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
                        chyba is Odmitnuto -> ukazStav(chyba.message.orEmpty(), R.color.chyba)
                        else -> ukazStav("Neodesláno, Jarvis není v síti", R.color.chyba)
                    }
                }
            }
        }
    }

    // Hlas

    private fun jeNahlas() = pamet.getBoolean("nahlas", true)

    private fun rekni(id: Long) {
        val pres = spojeni ?: return
        if (!jeNahlas() || nahravka != null) return
        mluvi.execute {
            // Hlas může být u počítače vypnutý. Text je na obrazovce tak jako tak.
            val wav = runCatching { pres.zvuk(id) }.getOrNull() ?: return@execute
            hlavni.post {
                if (sledovani != null && nahravka == null && jeNahlas()) {
                    runCatching { prehravac.prehraj(wav) }
                }
            }
        }
    }

    private fun ticho() = prehravac.ticho()

    private fun nahravej() {
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) != PackageManager.PERMISSION_GRANTED) {
            return vysvetliMikrofon()
        }
        ticho()
        nahravka = try {
            Nahravka()
        } catch (_: IllegalStateException) {
            return ukazStav("Mikrofon používá jiná aplikace", R.color.chyba)
        }
        mikrofon.performHapticFeedback(HapticFeedbackConstants.VIRTUAL_KEY)
        mikrofon.text = "Poslouchám… pusťte nebo ťukněte"
        mikrofon.background = pozadi(R.color.pozor, 28f)
    }

    /** Google Play chce vysvětlení dřív, než se systém zeptá na povolení. */
    private fun vysvetliMikrofon() {
        AlertDialog.Builder(this)
            .setTitle("Mikrofon pro mluvení s Jarvisem")
            .setMessage(
                "Aplikace nahrává, jen když držíte tlačítko nebo jste ho ťuknutím zapnuli. " +
                    "Nahrávka jde šifrovaně rovnou do vašeho počítače, kde se přepíše na text a smaže. " +
                    "Nikomu dalšímu se neposílá.",
            )
            .setPositiveButton("Pokračovat") { _, _ ->
                requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), 1)
            }
            .setNegativeButton("Teď ne", null)
            .show()
    }

    private fun domluveno(odeslat: Boolean) {
        val wav = nahravka?.konec()
        nahravka = null
        mikrofon.text = "Podržte a mluvte"
        mikrofon.background = pozadi(R.color.zare, 28f)
        if (!odeslat || wav == null) return
        ukazStav("Přepisuji", R.color.zare)
        naPozadi({ it.posli("/nahravka", wav, "audio/wav") }) { odpoved ->
            if (odpoved.isNull("text")) ukazStav("Nic jsem nezaslechl", R.color.tlumeny)
        }
    }

    // Párování

    private fun nactiKod() {
        val moznosti = GmsBarcodeScannerOptions.Builder()
            .setBarcodeFormats(Barcode.FORMAT_QR_CODE).build()
        val nejde = { chyba: Throwable ->
            Log.w("Jarvis", "čtečka kódů", chyba)
            ukazStav("Čtečka kódů není připravená, zkuste to za chvíli", R.color.chyba)
        }
        runCatching {
            GmsBarcodeScanning.getClient(this, moznosti).startScan()
                .addOnSuccessListener { sparuj(it.rawValue.orEmpty()) }
                .addOnFailureListener(nejde)
        }.onFailure(nejde)
    }

    private fun sparuj(kod: String) {
        val pozvanka = Pozvanka.precti(kod)
            ?: return ukazStav("Tohle není kód od Jarvise", R.color.chyba)
        ukazStav("Páruji…", R.color.zare)
        prace.execute {
            val vysledek = runCatching { Spojeni.sparuj(pozvanka) }
            hlavni.post {
                if (isDestroyed) return@post
                vysledek.onSuccess {
                    it.uloz(pamet)
                    prejdiNa(Spojeni(it))
                }.onFailure {
                    val proc = if (it is Odmitnuto) it.message.orEmpty() else {
                        "Počítač neodpovídá. Je telefon na stejné Wi‑Fi a povolil Jarvise firewall?"
                    }
                    ukazStav(proc, R.color.chyba)
                }
            }
        }
    }

    private fun odebran() {
        zapomen()
        ukazStav("Telefon už nemá přístup, spárujte ho znovu", R.color.chyba)
    }

    private fun zapomen() {
        pamet.edit().remove("klic").apply()
        prejdiNa(null)
    }

    private fun prejdiNa(nove: Spojeni?) {
        sledovani?.konec()
        sledovani = null
        spojeni = nove
        otazka = 0
        naposledy = 0
        ukaz()
        sleduj()
    }

    // Vzhled

    private fun ukaz() {
        val obsah = sloupec().apply {
            setBackgroundColor(getColor(R.color.pozadi))
            setOnApplyWindowInsetsListener { v, okraje ->
                val kraj = okraje.getInsets(
                    WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime(),
                )
                v.setPadding(kraj.left + dp(16), kraj.top + dp(12), kraj.right + dp(16), kraj.bottom + dp(12))
                // Naležato by se vedle klávesnice nevešlo celé.
                if (spojeni != null && nahravka == null) {
                    val nalezato = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE
                    val pise = okraje.isVisible(WindowInsets.Type.ime())
                    mikrofon.visibility = if (nalezato && pise) View.GONE else View.VISIBLE
                }
                WindowInsets.CONSUMED
            }
        }
        stav = popisek("", 14f, R.color.tlumeny).apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
        }
        if (spojeni == null) uvod(obsah) else hovor(obsah)
        setContentView(obsah)
        obsah.requestApplyInsets()
    }

    private fun uvod(obsah: LinearLayout) {
        obsah.gravity = Gravity.CENTER_VERTICAL
        obsah.addView(popisek("Jarvis", 34f, R.color.zare))
        obsah.addView(
            popisek(
                "Mluvte se svým Jarvisem z domácí Wi‑Fi.\n\n" +
                    "Řekněte u počítače „spáruj telefon“, nebo to vyberte v nabídce Jarvise u hodin. " +
                    "Pak načtěte kód z obrazovky.",
                17f,
                R.color.text,
            ),
            sirka(12),
        )
        obsah.addView(tlacitko("Načíst kód", R.color.zare) { nactiKod() }, sirka(28))
        obsah.addView(stav, sirka(16))
    }

    @SuppressLint("ClickableViewAccessibility") // Klepnutí ze čtečky obrazovky řeší OnClickListener.
    private fun hovor(obsah: LinearLayout) {
        hlas = popisek("", 14f, R.color.zare).apply {
            setPadding(dp(12), dp(14), dp(4), dp(14))
            setOnClickListener {
                pamet.edit().putBoolean("nahlas", !jeNahlas()).apply()
                if (!jeNahlas()) ticho()
                popisHlas()
            }
        }
        popisHlas()
        val odpojit = popisek("Odpojit", 14f, R.color.tlumeny).apply {
            setPadding(dp(12), dp(14), 0, dp(14))
            setOnClickListener { zeptejSeNaOdpojeni() }
        }
        obsah.addView(
            LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(stav, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                addView(hlas)
                addView(odpojit)
            },
        )
        ukazStav("Hledám Jarvise v síti…", R.color.tlumeny)

        rozhovor = sloupec().apply { gravity = Gravity.BOTTOM }
        posuvnik = ScrollView(this).apply {
            isFillViewport = true
            addView(rozhovor)
        }
        obsah.addView(posuvnik, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))

        karta = sloupec().apply {
            background = pozadi(R.color.karta, 18f)
            setPadding(dp(16), dp(14), dp(16), dp(14))
            visibility = View.GONE
        }
        obsah.addView(karta, sirka(10))

        vstup = EditText(this).apply {
            hint = "Napište Jarvisovi"
            maxLines = 4
            imeOptions = EditorInfo.IME_ACTION_SEND
            inputType = EditorInfo.TYPE_CLASS_TEXT or EditorInfo.TYPE_TEXT_FLAG_CAP_SENTENCES
            background = pozadi(R.color.karta, 24f)
            setPadding(dp(18), dp(12), dp(18), dp(12))
            setOnEditorActionListener { _, akce, _ -> (akce == EditorInfo.IME_ACTION_SEND).also { if (it) odesliText() } }
        }
        obsah.addView(
            LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(vstup, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                addView(
                    tlacitko("Poslat", R.color.karta) { odesliText() },
                    LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply { leftMargin = dp(8) },
                )
            },
            sirka(12),
        )

        var stisknuto = 0L
        mikrofon = tlacitko("Podržte a mluvte", R.color.zare) {
            if (nahravka == null) nahravej() else domluveno(true)
        }.apply {
            minHeight = dp(64)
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
        }
        obsah.addView(mikrofon, sirka(12))
    }

    private fun popisHlas() {
        hlas.text = if (jeNahlas()) "Hlas zapnutý" else "Hlas vypnutý"
        hlas.setTextColor(getColor(if (jeNahlas()) R.color.zare else R.color.tlumeny))
    }

    private fun zeptejSeNaOdpojeni() {
        AlertDialog.Builder(this)
            .setTitle("Odpojit od Jarvise?")
            .setMessage("Příště bude potřeba telefon znovu spárovat. V počítači ho odeberete v nabídce u hodin.")
            .setPositiveButton("Odpojit") { _, _ -> zapomen() }
            .setNegativeButton("Zrušit", null)
            .show()
    }

    private fun odesliText() {
        val text = vstup.text.toString().trim()
        if (text.isEmpty()) return
        ticho()
        naPozadi({ it.posli("/rekni", JSONObject().put("text", text)) }) {
            // Nepovedené odeslání text ve vstupu nechá.
            if (vstup.text.toString().trim() == text) vstup.text.clear()
        }
    }

    private fun bublina(text: String, typ: String) {
        val moje = typ == "vy"
        val bublina = popisek(if (typ == "oznameni") "⏰ $text" else text, 17f, R.color.text).apply {
            background = pozadi(if (moje) R.color.moje else R.color.karta, 18f)
            setPadding(dp(14), dp(10), dp(14), dp(10))
            setTextIsSelectable(true)
        }
        rozhovor.addView(
            bublina,
            LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply {
                topMargin = dp(8)
                gravity = if (moje) Gravity.END else Gravity.START
                if (moje) leftMargin = dp(48) else rightMargin = dp(48)
            },
        )
        if (rozhovor.childCount > 200) rozhovor.removeViewAt(0)
        posuvnik.post { posuvnik.fullScroll(View.FOCUS_DOWN) }
    }

    private fun zeptejSe(id: Long, text: String, detail: String?, pevne: Boolean) {
        otazka = id
        karta.removeAllViews()
        karta.addView(popisek(text, 17f, R.color.text))
        if (detail != null) {
            karta.addView(
                popisek(detail, 14f, R.color.pozor).apply {
                    typeface = Typeface.MONOSPACE
                    setTextIsSelectable(true)
                },
                sirka(8),
            )
        }
        karta.addView(
            LinearLayout(this).apply {
                addView(tlacitko("Ne", R.color.pozadi) { odpovez(id, false) }, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                addView(
                    tlacitko(if (pevne) "Potvrzuji" else "Ano", if (pevne) R.color.pozor else R.color.zare) { odpovez(id, true) },
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(10) },
                )
            },
            sirka(12),
        )
        karta.visibility = View.VISIBLE
        karta.performHapticFeedback(HapticFeedbackConstants.LONG_PRESS)
        posuvnik.post { posuvnik.fullScroll(View.FOCUS_DOWN) }
    }

    private fun odpovez(id: Long, ano: Boolean) {
        ticho()
        odlozOtazku(id)
        posli("/odpovez", JSONObject().put("id", id).put("ano", ano))
    }

    private fun odlozOtazku(id: Long) {
        if (id == otazka) {
            otazka = 0
            karta.visibility = View.GONE
        }
    }

    private fun ukazStav(text: String, barva: Int) {
        stav.text = text
        stav.setTextColor(getColor(barva))
    }

    private fun dp(kolik: Int) = (kolik * resources.displayMetrics.density).toInt()

    private fun sloupec() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

    private fun sirka(nad: Int) =
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply { topMargin = dp(nad) }

    private fun popisek(text: String, velikost: Float, barva: Int) = TextView(this).apply {
        this.text = text
        textSize = velikost
        setTextColor(getColor(barva))
        setLineSpacing(0f, 1.15f)
    }

    private fun pozadi(barva: Int, roh: Float) = GradientDrawable().apply {
        setColor(getColor(barva))
        cornerRadius = roh * resources.displayMetrics.density
    }

    private fun tlacitko(text: String, barva: Int, akce: () -> Unit) = Button(this).apply {
        this.text = text
        isAllCaps = false
        textSize = 16f
        stateListAnimator = null
        val tmave = barva == R.color.zare || barva == R.color.pozor
        setTextColor(getColor(if (tmave) R.color.pozadi else R.color.text))
        background = RippleDrawable(ColorStateList.valueOf(0x33FFFFFF), pozadi(barva, 28f), null)
        setPadding(dp(18), dp(12), dp(18), dp(12))
        setOnClickListener { akce() }
    }
}
