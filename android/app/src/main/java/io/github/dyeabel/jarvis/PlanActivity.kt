package io.github.dyeabel.jarvis

import android.content.res.ColorStateList
import android.os.Bundle
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.view.Gravity
import android.view.View
import android.view.inputmethod.EditorInfo
import android.widget.EditText
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.ProgressBar
import android.widget.ScrollView
import java.io.IOException
import kotlin.concurrent.thread
import org.json.JSONArray
import org.json.JSONObject

/** Úkoly, návyky, projekty a měření času z počítače. */
class PlanActivity : Obrazovka() {
    private var plan: JSONObject? = null
    private var hlaska = "Načítám"
    private var chyba = false

    /** Odpovědi mohou přijít v jiném pořadí, než se ptalo. Platí ta poslední. */
    private var dotaz = 0

    /** Změna je na cestě, druhé ťuknutí by ji zopakovalo. */
    private var meni = false
    private var vstup: EditText? = null
    private var posuvnik: ScrollView? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        ukaz()
        vstup?.setText(savedInstanceState?.getString(ROZEPSANE).orEmpty())
    }

    override fun onSaveInstanceState(stav: Bundle) {
        super.onSaveInstanceState(stav)
        stav.putString(ROZEPSANE, vstup?.text.toString())
    }

    override fun onStart() {
        super.onStart()
        zeptejSe(null)
    }

    /** Pošle změnu, bez ní se jen podívá. Odpověď je pokaždé celý plán. */
    private fun zeptejSe(zmena: JSONObject?, potom: () -> Unit = {}) {
        val pocitac = Pocitac.nacti(volby.pamet) ?: return finish()
        if (zmena != null && meni) return
        if (zmena != null) meni = true
        val cislo = ++dotaz
        thread {
            val vysledek = runCatching {
                val spojeni = Spojeni(pocitac) { volby.otviratTady }
                if (zmena == null) spojeni.ukoly() else spojeni.posliNove("/ukoly", zmena.toString().toByteArray())
            }
            runOnUiThread {
                if (zmena != null) meni = false
                if (isDestroyed) return@runOnUiThread
                vysledek.onSuccess { potom() }
                if (cislo != dotaz) return@runOnUiThread
                vysledek.onSuccess {
                    plan = it
                    hlaska = it.optString("zprava")
                }
                vysledek.onFailure {
                    hlaska = if (it is Odmitnuto) it.message.orEmpty() else "Počítač není dostupný"
                    if (it !is IOException) hlaska = "Plánu z počítače nerozumím"
                }
                chyba = vysledek.isFailure
                ukaz()
            }
        }
    }

    override fun ukaz() {
        val kde = posuvnik?.scrollY ?: 0
        pripravBarvy()
        val obsah = sloupec()
        obsah.addView(
            LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(ikona(R.drawable.zpet, "Zpět", barvy.text) { finish() })
                addView(
                    nadpis("Plán", 22f),
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(8) },
                )
            },
        )
        if (hlaska.isNotEmpty()) {
            obsah.addView(
                popisek(hlaska, 14f, if (chyba) barvy.chyba else barvy.tlumeny).apply {
                    accessibilityLiveRegion = View.ACCESSIBILITY_LIVE_REGION_POLITE
                    setPadding(dp(16), 0, dp(16), 0)
                },
                sirka(4),
            )
        }
        obsah.addView(pridani(vstup?.text ?: ""), sirka(10))
        val seznam = sloupec().apply { setPadding(0, 0, 0, dp(16)) }
        plan?.let {
            kalendar(seznam, it.polozky("kalendar"))
            ukoly(seznam, it.polozky("ukoly"))
            navyky(seznam, it.polozky("navyky"))
            cas(seznam, it)
            projekty(seznam, it.polozky("projekty"))
        }
        val novy = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
            addView(seznam)
        }
        posuvnik = novy
        obsah.addView(novy, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
        odsad(obsah)
        novy.post { novy.scrollTo(0, kde) }
    }

    private fun pridani(rozepsano: CharSequence) = LinearLayout(this).apply {
        gravity = Gravity.CENTER_VERTICAL
        background = pozadi(barvy.karta, 26, barvy.linka)
        setPadding(dp(16), 0, dp(4), 0)
        val pole = EditText(context).apply {
            hint = "Přidat úkol, třeba „zavolat účetní do pátku“"
            setText(rozepsano)
            textSize = 16f
            setTextColor(barvy.text)
            setHintTextColor(barvy.tlumeny)
            background = null
            isSingleLine = true
            minHeight = dp(52)
            imeOptions = EditorInfo.IME_ACTION_DONE
            inputType = EditorInfo.TYPE_CLASS_TEXT or EditorInfo.TYPE_TEXT_FLAG_CAP_SENTENCES
        }
        fun pridej() {
            val text = pole.text.toString().trim()
            if (text.isEmpty()) return
            // Text zmizí, až když ho počítač přijme.
            zeptejSe(JSONObject().put("pridej", text)) { vstup?.text = null }
        }
        vstup = pole
        pole.setOnEditorActionListener { _, akce, _ -> (akce == EditorInfo.IME_ACTION_DONE).also { if (it) pridej() } }
        addView(pole, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
        addView(ikona(R.drawable.plus, "Přidat úkol", barvy.zare) { pridej() })
    }

    private fun kalendar(kam: LinearLayout, vse: List<JSONObject>) {
        if (vse.isEmpty()) return
        skupina(kam, "Kalendář") {
            vse.groupBy { it.optString("den") }.forEach { (den, udalosti) ->
                addView(popisek(den, 13f, barvy.tlumeny), sirka(12))
                udalosti.forEach {
                    val misto = it.optString("misto").replace("\n", ", ")
                    val nazev = it.optString("nazev") + if (misto.isEmpty()) "" else " ($misto)"
                    addView(
                        LinearLayout(context).apply {
                            addView(popisek(nazev, 16f, barvy.text), LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                            addView(popisek(it.optString("cas"), 14f, barvy.tlumeny).apply { setPadding(dp(12), 0, 0, 0) })
                        },
                        sirka(4),
                    )
                }
            }
        }
    }

    private fun ukoly(kam: LinearLayout, vse: List<JSONObject>) {
        val (ted, potom) = vse.partition { it.optBoolean("dnes") }
        if (vse.isEmpty()) {
            skupina(kam, "Úkoly") { addView(popisek("Žádný úkol nečeká.", 15f, barvy.tlumeny), sirka(12)) }
        }
        for ((jmeno, cast) in listOf("Dnes" to ted, "Potom" to potom)) {
            if (cast.isEmpty()) continue
            skupina(kam, jmeno) {
                cast.forEach { ukol ->
                    val text = ukol.optString("text")
                    val podrobnosti = listOf(
                        if (ukol.optString("priorita") == "vysoka") "důležité" else "",
                        ukol.optString("termin"),
                        ukol.slovo("projekt"),
                        ukol.optString("kategorie"),
                    ).filter { it.isNotEmpty() }.joinToString(" · ")
                    val barva = if (ukol.optBoolean("pozde")) barvy.chyba else barvy.tlumeny
                    radek(text, podrobnosti, barva, false, "Splnit: $text") {
                        val ktery = JSONObject().put("id", ukol.getLong("id")).put("den", ukol.opt("den"))
                        zeptejSe(JSONObject().put("hotovo", ktery))
                    }
                }
            }
        }
    }

    private fun navyky(kam: LinearLayout, vse: List<JSONObject>) {
        if (vse.isEmpty()) return
        skupina(kam, "Návyky") {
            vse.forEach { navyk ->
                val jmeno = navyk.optString("nazev")
                val dnes = navyk.optBoolean("dnes")
                val popis = "${navyk.optString("jak")} · ${navyk.optString("serie")}"
                radek(jmeno, popis, barvy.tlumeny, dnes, if (dnes) "Dnes splněno: $jmeno" else "Dnes splnit: $jmeno") {
                    zeptejSe(JSONObject().put("navyk", navyk.getLong("id")))
                }
            }
        }
    }

    private fun cas(kam: LinearLayout, plan: JSONObject) {
        val meri = plan.slovo("meri")
        val dnes = plan.polozky("cas")
        if (meri.isEmpty() && dnes.isEmpty()) return
        skupina(kam, "Čas dnes") {
            dnes.forEach {
                addView(
                    LinearLayout(context).apply {
                        addView(popisek(it.optString("co"), 16f, barvy.text), LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f))
                        addView(popisek(it.optString("delka"), 16f, barvy.tlumeny))
                    },
                    sirka(12),
                )
            }
            val posledni = dnes.firstOrNull()?.optString("co")
            when {
                meri.isNotEmpty() -> tlacitko("Přestat měřit: $meri", barvy.zare) { zeptejSe(JSONObject().put("mer", "")) }
                posledni != null -> tlacitko("Měřit: $posledni", barvy.pozadi) { zeptejSe(JSONObject().put("mer", posledni)) }
                else -> null
            }?.let { addView(it, sirka(12)) }
        }
    }

    private fun projekty(kam: LinearLayout, vse: List<JSONObject>) {
        if (vse.isEmpty()) return
        skupina(kam, "Projekty") {
            vse.forEach { projekt ->
                addView(popisek(projekt.optString("nazev"), 16f, barvy.text), sirka(12))
                val hotovo = projekt.optInt("hotovo")
                val vsech = hotovo + projekt.optInt("zbyva")
                val stav = if (vsech == 0) "zatím bez úkolů" else "hotovo $hotovo z $vsech"
                val popis = listOf(stav, projekt.slovo("termin")).filter { it.isNotEmpty() }.joinToString(" · ")
                addView(popisek(popis, 13f, barvy.tlumeny), sirka(2))
                if (vsech > 0) {
                    addView(
                        ProgressBar(context, null, android.R.attr.progressBarStyleHorizontal).apply {
                            max = vsech
                            progress = hotovo
                            progressTintList = ColorStateList.valueOf(barvy.zare)
                            progressBackgroundTintList = ColorStateList.valueOf(barvy.linka)
                        },
                        sirka(4),
                    )
                }
            }
        }
    }

    private fun skupina(kam: LinearLayout, jmeno: String, obsah: LinearLayout.() -> Unit) {
        kam.addView(
            nadpis(jmeno, 14f).apply {
                setTextColor(barvy.zare)
                setPadding(dp(16), 0, 0, 0)
            },
            sirka(18),
        )
        kam.addView(
            sloupec().apply {
                background = pozadi(barvy.karta, 22)
                setPadding(dp(16), dp(2), dp(16), dp(14))
                obsah()
            },
            sirka(8),
        )
    }

    /** Kolečko, které jde odškrtnout, a vedle něj dva řádky textu. */
    private fun LinearLayout.radek(jmeno: String, popis: String, barva: Int, hotovo: Boolean, akce: String, odskrtni: () -> Unit) {
        val text = SpannableStringBuilder(jmeno)
        if (popis.isNotEmpty()) {
            text.append("\n$popis")
            text.setSpan(RelativeSizeSpan(0.82f), jmeno.length, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            text.setSpan(ForegroundColorSpan(barva), jmeno.length, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        addView(
            LinearLayout(context).apply {
                gravity = Gravity.CENTER_VERTICAL
                val obrazek = if (hotovo) R.drawable.splneno else R.drawable.nesplneno
                addView(ikona(obrazek, akce, if (hotovo) barvy.zare else barvy.tlumeny, odskrtni))
                addView(
                    popisek("", 16f, barvy.text).apply { this.text = text },
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(6) },
                )
            },
            sirka(8),
        )
    }

    private companion object {
        const val ROZEPSANE = "rozepsane"
    }
}

/** Seznam z odpovědi. Co v ní chybí, je prázdné. */
private fun JSONObject.polozky(jmeno: String): List<JSONObject> {
    val vse = optJSONArray(jmeno) ?: JSONArray()
    return List(vse.length()) { vse.getJSONObject(it) }
}

/** Prázdné místo `null`, ze kterého by `optString` udělal slovo „null“. */
private fun JSONObject.slovo(jmeno: String) = if (isNull(jmeno)) "" else optString(jmeno)
