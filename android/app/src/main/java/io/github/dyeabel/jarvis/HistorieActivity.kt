package io.github.dyeabel.jarvis

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.Color
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.TextUtils
import android.text.TextWatcher
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.ScrollView
import android.widget.TextView
import org.json.JSONObject
import kotlin.concurrent.thread

private const val KTERY = "ktery"
private const val NAZEV = "nazev"
private const val HLEDANI = "hledani"

/** Než se začne hledat, počká se, jestli uživatel nepíše dál. */
private const val DOPSANO_MS = 250L

private fun navrat(kde: Activity) =
    kde.startActivity(Intent(kde, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_CLEAR_TOP))

/** Nabídka jako levý panel okna u počítače: kam jít a pod tím dřívější rozhovory. */
class HistorieActivity : Obrazovka() {
    private val hlavni = Handler(Looper.getMainLooper())
    private var odpoved: JSONObject? = null
    private var chyba = ""

    /** Platí jen odpověď na poslední dotaz. */
    private var dotaz = 0
    private var hledani = ""
    private lateinit var seznam: LinearLayout
    private val hledej = Runnable { zeptejSe() }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        hledani = savedInstanceState?.getString(HLEDANI).orEmpty()
        ukaz()
    }

    override fun onSaveInstanceState(stav: Bundle) {
        super.onSaveInstanceState(stav)
        stav.putString(HLEDANI, hledani)
    }

    /** I po návratu z rozhovoru, mohl v něm být smazaný. */
    override fun onStart() {
        super.onStart()
        prekresliPriZmene()
        zeptejSe()
    }

    private fun zeptejSe(zmena: JSONObject? = null, potom: () -> Unit = {}) {
        val pocitac = Pocitac.nacti(volby.pamet) ?: return finish()
        val cislo = ++dotaz
        val co = hledani
        thread(name = "historie") {
            val spojeni = Spojeni(pocitac)
            val vysledek = runCatching { if (zmena == null) spojeni.historie(co) else spojeni.historie(zmena) }
            hlavni.post {
                if (isDestroyed) return@post
                if (zmena != null && vysledek.isSuccess) return@post potom()
                if (cislo != dotaz) return@post
                vysledek.onSuccess { odpoved = it }
                chyba = vysledek.exceptionOrNull()?.let(::proc).orEmpty()
                ukazSeznam()
            }
        }
    }

    override fun ukaz() {
        pripravBarvy()
        val obsah = sloupec()
        obsah.addView(
            LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(ikona(R.drawable.zpet, "Zpět", barvy.text) { finish() })
                addView(
                    nadpis("Luna", 24f),
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(8) },
                )
            },
        )
        val vse = sloupec().apply { setPadding(0, 0, 0, dp(16)) }
        vse.addView(cesta(R.drawable.nova, "Nová konverzace") {
            zeptejSe(JSONObject().put("nova", JSONObject())) { navrat(this) }
        }, sirka(4))
        // Zpět z plánu i z nastavení vede do rozhovoru, nabídka by tu jen překážela.
        vse.addView(cesta(R.drawable.plan, "Plán") {
            startActivity(Intent(this, PlanActivity::class.java))
            finish()
        }, sirka(0))
        vse.addView(cesta(R.drawable.nastaveni, "Nastavení") {
            startActivity(
                Intent(this, NastaveniActivity::class.java)
                    .putExtra(NASTAVENI_NAPOSLEDY, intent.getLongExtra(NASTAVENI_NAPOSLEDY, 0)),
            )
            finish()
        }, sirka(0))
        vse.addView(pole(), sirka(12))
        seznam = sloupec()
        vse.addView(seznam, sirka(0))
        obsah.addView(
            ScrollView(this).apply {
                isVerticalScrollBarEnabled = false
                addView(vse)
            },
            LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f),
        )
        ukazSeznam()
        odsad(obsah)
    }

    private fun cesta(obrazek: Int, jmeno: String, akce: () -> Unit) = popisek(jmeno, 17f, barvy.text).apply {
        gravity = Gravity.CENTER_VERTICAL
        minHeight = dp(52)
        setPadding(dp(12), 0, dp(12), 0)
        compoundDrawablePadding = dp(16)
        val ikona = context.getDrawable(obrazek)?.mutate()?.apply {
            setTint(barvy.tlumeny)
            setBounds(0, 0, dp(24), dp(24))
        }
        setCompoundDrawablesRelative(ikona, null, null, null)
        background = tukaci(Color.TRANSPARENT, 14)
        setOnClickListener { akce() }
    }

    private fun pole() = EditText(this).apply {
        hint = "Hledat v rozhovorech"
        setText(hledani)
        textSize = 16f
        setTextColor(barvy.text)
        setHintTextColor(barvy.tlumeny)
        isSingleLine = true
        minHeight = dp(48)
        imeOptions = EditorInfo.IME_ACTION_SEARCH
        background = pozadi(barvy.karta, 24, barvy.linka)
        setPadding(dp(14), 0, dp(16), 0)
        compoundDrawablePadding = dp(10)
        val lupa = context.getDrawable(R.drawable.hledat)?.mutate()?.apply {
            setTint(barvy.tlumeny)
            setBounds(0, 0, dp(20), dp(20))
        }
        setCompoundDrawablesRelative(lupa, null, null, null)
        addTextChangedListener(object : TextWatcher {
            override fun beforeTextChanged(s: CharSequence?, od: Int, pocet: Int, potom: Int) = Unit
            override fun onTextChanged(s: CharSequence?, od: Int, predtim: Int, pocet: Int) = Unit
            override fun afterTextChanged(s: Editable?) {
                hledani = s?.toString()?.trim().orEmpty()
                hlavni.removeCallbacks(hledej)
                hlavni.postDelayed(hledej, DOPSANO_MS)
            }
        })
    }

    private fun ukazSeznam() {
        seznam.removeAllViews()
        fun zprava(text: String, barva: Int) =
            seznam.addView(popisek(text, 15f, barva).apply { setPadding(dp(12), 0, dp(12), 0) }, sirka(16))
        if (chyba.isNotEmpty()) zprava(chyba, barvy.chyba)
        val vse = odpoved ?: return
        val rozhovory = vse.optJSONArray("rozhovory")?.let { r -> List(r.length()) { r.getJSONObject(it) } }.orEmpty()
        rozhovory.groupBy { it.optString("skupina") }.forEach { (skupina, cast) ->
            seznam.addView(
                nadpis(skupina, 13f).apply {
                    setTextColor(barvy.tlumeny)
                    setPadding(dp(12), 0, 0, 0)
                },
                sirka(18),
            )
            cast.forEachIndexed { i, r -> seznam.addView(radek(r), sirka(if (i == 0) 4 else 0)) }
        }
        when {
            rozhovory.isNotEmpty() -> if (vse.optInt("dalsich") > 0) zprava("Starší rozhovory najdete hledáním.", barvy.tlumeny)
            hledani.isNotEmpty() -> zprava("Nic takového v rozhovorech není.", barvy.tlumeny)
            !vse.optBoolean("uklada", true) ->
                zprava("Rozhovory se neukládají. Zapnout to jde v nastavení Luny u počítače.", barvy.tlumeny)
            chyba.isEmpty() -> zprava("Zatím tu žádný rozhovor není.", barvy.tlumeny)
        }
    }

    private fun radek(r: JSONObject) = LinearLayout(this).apply {
        gravity = Gravity.CENTER_VERTICAL
        minimumHeight = dp(48)
        setPadding(dp(12), dp(6), dp(12), dp(6))
        background = tukaci(Color.TRANSPARENT, 14)
        val nazev = r.optString("nazev")
        addView(
            popisek(nazev, 16f, barvy.text).apply {
                maxLines = 1
                ellipsize = TextUtils.TruncateAt.END
            },
            LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f),
        )
        addView(popisek(r.optString("kdy"), 13f, barvy.tlumeny).apply { setPadding(dp(12), 0, 0, 0) })
        setOnClickListener {
            startActivity(
                Intent(context, RozhovorActivity::class.java).putExtra(KTERY, r.getLong("id")).putExtra(NAZEV, nazev),
            )
        }
    }
}

/** Starší rozhovor. Jen se čte, dokud v něm uživatel nechce pokračovat. */
class RozhovorActivity : SRozhovorem() {
    private val ktery by lazy { intent.getLongExtra(KTERY, 0) }
    private var zpravy: List<Zprava>? = null
    private var hlaska = "Načítám"
    private lateinit var stav: TextView

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        ukaz()
        zavolej({ it.rozhovor(ktery) }) {
            zpravy = zpravyZHistorie(it, 0)
            hlaska = ""
            ukaz()
        }
    }

    override fun onStart() {
        super.onStart()
        prekresliPriZmene()
    }

    private fun <T> zavolej(co: (Spojeni) -> T, potom: (T) -> Unit) {
        val pocitac = Pocitac.nacti(volby.pamet) ?: return finish()
        thread(name = "rozhovor") {
            val vysledek = runCatching { co(Spojeni(pocitac)) }
            hlavni.post {
                if (isDestroyed) return@post
                vysledek.onSuccess(potom).onFailure {
                    hlaska = proc(it)
                    ukazHlasku(barvy.chyba)
                }
            }
        }
    }

    override fun stahni(cislo: Long, potom: (Bitmap) -> Unit) =
        zavolej({ obrazky.nacti(cislo, it::obrazek) }, potom)

    private fun ukazHlasku(barva: Int) {
        stav.text = hlaska
        stav.setTextColor(barva)
        stav.visibility = if (hlaska.isEmpty()) View.GONE else View.VISIBLE
    }

    override fun ukaz() {
        pripravBarvy()
        val nazev = intent.getStringExtra(NAZEV).orEmpty()
        val obsah = sloupec()
        obsah.addView(
            LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(ikona(R.drawable.zpet, "Zpět", barvy.text) { finish() })
                addView(
                    nadpis(nazev, 18f).apply {
                        maxLines = 1
                        ellipsize = TextUtils.TruncateAt.END
                    },
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(8) },
                )
                addView(ikona(R.drawable.smazat, "Smazat rozhovor", barvy.tlumeny) { smaz(nazev) })
            },
        )
        stav = popisek("", 14f, barvy.tlumeny).apply {
            accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
            setPadding(dp(4), 0, dp(4), 0)
        }
        obsah.addView(stav, sirka(4))
        ukazHlasku(barvy.tlumeny)
        pripravRozhovor()
        obsah.addView(posuvnik, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
        obsah.addView(
            tlacitko("Pokračovat v rozhovoru", barvy.zare) {
                zavolej({ it.historie(JSONObject().put("navaz", ktery)) }) { navrat(this) }
            },
            sirka(8),
        )
        zpravy?.let { vse -> vse.forEachIndexed { i, zprava -> bublina(zprava, vse.getOrNull(i - 1)) } }
        odsad(obsah)
    }

    private fun smaz(nazev: String) =
        dotaz("Smazat rozhovor?", "„$nazev“ zmizí z telefonu i z počítače. Vrátit to nejde.", "Smazat", "Nechat") {
            zavolej({ it.historie(JSONObject().put("smaz", ktery)) }) { finish() }
        }
}
