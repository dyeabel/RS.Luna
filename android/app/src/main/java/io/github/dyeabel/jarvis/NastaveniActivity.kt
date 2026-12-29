package io.github.dyeabel.jarvis

import android.app.StatusBarManager
import android.appwidget.AppWidgetManager
import android.content.ComponentName
import android.content.Intent
import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.Icon
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.ForegroundColorSpan
import android.text.style.RelativeSizeSpan
import android.view.Gravity
import android.view.View
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.time.temporal.ChronoUnit
import java.util.Locale

/** Číslo poslední zprávy v rozhovoru, aby šlo smazat všechno až po ni. */
const val NASTAVENI_NAPOSLEDY = "naposledy"

/** Nastavení aplikace. Každá změna platí hned. */
class NastaveniActivity : Obrazovka() {
    private var posuvnik: ScrollView? = null
    private var povoleno: List<Boolean>? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        ukaz()
    }

    /** Po návratu z nastavení telefonu může být povoleno víc než předtím. */
    override fun onStart() {
        super.onStart()
        if (povoleno != stavPovoleni()) ukaz()
        upozorneni.naplanuj()
    }

    override fun onRequestPermissionsResult(kod: Int, povoleni: Array<out String>, vysledky: IntArray) {
        super.onRequestPermissionsResult(kod, povoleni, vysledky)
        ukaz()
        // Po druhém odmítnutí už se systém neptá, zbývá jeho nastavení.
        if (kod == POVOLIT_UPOZORNENI && !upozorneni.povolena &&
            povoleni.any { !shouldShowRequestPermissionRationale(it) }
        ) {
            otevriNastaveniOznameni()
        }
    }

    /** Spojení na pozadí jde vypnout i tlačítkem v oznámení. */
    private fun stavPovoleni() = listOf(upozorneni.povolena, upozorneni.presna, volby.pozadi)

    override fun ukaz() {
        val kde = posuvnik?.scrollY ?: 0
        pripravBarvy()
        povoleno = stavPovoleni()
        val volbyVsechny = sloupec().apply { setPadding(0, 0, 0, dp(16)) }
        vzhled(volbyVsechny)
        zvuk(volbyVsechny)
        pripominky(volbyVsechny)
        rychle(volbyVsechny)
        displej(volbyVsechny)
        pocitac(volbyVsechny)
        volbyVsechny.addView(
            popisek(
                veta(R.string.verze, BuildConfig.VERSION_NAME),
                13f,
                barvy.tlumeny,
            ).apply { gravity = Gravity.CENTER },
            sirka(20),
        )
        val obsah = sloupec()
        obsah.addView(
            LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(ikona(R.drawable.zpet, veta(R.string.zpet), barvy.text) { finish() })
                addView(
                    nadpis(veta(R.string.nastaveni), 24f),
                    LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { leftMargin = dp(8) },
                )
            },
        )
        val novy = ScrollView(this).apply {
            isVerticalScrollBarEnabled = false
            addView(volbyVsechny)
        }
        posuvnik = novy
        obsah.addView(novy, LayoutParams(LayoutParams.MATCH_PARENT, 0, 1f))
        odsad(obsah)
        novy.post { novy.scrollTo(0, kde) }
    }

    private fun vzhled(kam: LinearLayout) = sekce(kam, R.drawable.motiv, veta(R.string.vzhled)) {
        // Jazyky se jmenují vlastním jménem, najde je i ten, kdo tomu současnému nerozumí.
        val jazyky = listOf(veta(R.string.podle_telefonu) to Jazyk.TELEFON, "Čeština" to Jazyk.CS, "English" to Jazyk.EN) // vnitřní: jazyk pod svým jménem
        vyber(veta(R.string.jazyk_aplikace), jazyky, volby.jazyk) {
            volby.jazyk = it
            upozorneni.prejmenuj()
            Widget.prekresli(this@NastaveniActivity)
            ukaz()
        }
        vyber(veta(R.string.motiv), Motiv.entries.map { veta(it.jmeno) to it }, volby.motiv) {
            volby.motiv = it
            ukaz()
        }
        addView(popisek(veta(R.string.barva), 16f, barvy.text), sirka(16))
        addView(
            LinearLayout(context).apply {
                Odstin.entries.forEach { odstin ->
                    addView(
                        kolecko(odstin),
                        LayoutParams(dp(48), dp(48)).apply { rightMargin = dp(12) },
                    )
                }
            },
            sirka(8),
        )
        val velikosti = listOf(
            veta(R.string.pismo_male) to 0.88f,
            veta(R.string.pismo_bezne) to 1f,
            veta(R.string.pismo_vetsi) to 1.2f,
            veta(R.string.pismo_velke) to 1.4f,
        )
        vyber(veta(R.string.pismo), velikosti, volby.pismo) {
            volby.pismo = it
            ukaz()
        }
        addView(
            popisek(veta(R.string.pismo_ukazka), 16f * volby.pismo, barvy.text).apply {
                background = pozadi(barvy.moje, 16)
                setPadding(dp(14), dp(8), dp(14), dp(8))
            },
            LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply { topMargin = dp(12) },
        )
    }

    private fun zvuk(kam: LinearLayout) = sekce(kam, R.drawable.hlas, veta(R.string.hlas)) {
        prepinac(
            veta(R.string.plynuly),
            veta(R.string.plynuly_popis),
            volby.hovor,
        ) { volby.hovor = it }
        prepinac(veta(R.string.nahlas), veta(R.string.nahlas_popis), volby.nahlas) { volby.nahlas = it }
        val rychlosti = listOf(
            veta(R.string.rychlost_08) to 0.8f,
            "1×" to 1f,
            veta(R.string.rychlost_12) to 1.2f,
            veta(R.string.rychlost_14) to 1.4f,
        )
        vyber(veta(R.string.rychlost), rychlosti, volby.rychlost) {
            volby.rychlost = it
            ukaz()
        }
    }

    private fun pripominky(kam: LinearLayout) = sekce(kam, R.drawable.zvonek, veta(R.string.pripominky)) {
        prepinac(
            veta(R.string.zavrena),
            veta(R.string.zavrena_popis),
            volby.upozornovat,
        ) {
            volby.upozornovat = it
            upozorneni.naplanuj()
            ukaz()
        }
        if (!volby.upozornovat) return@sekce
        val chybi = when {
            !upozorneni.povolena -> veta(R.string.chybi_oznameni) to veta(R.string.povolit_oznameni)
            !upozorneni.presna -> veta(R.string.chybi_presnost) to veta(R.string.povolit_presnost)
            else -> null
        }
        if (chybi == null) {
            addView(popisek(nejblizsi(), 14f, barvy.tlumeny), sirka(8))
        } else {
            addView(popisek(chybi.first, 14f, barvy.pozor), sirka(8))
            addView(tlacitko(chybi.second, barvy.zare) { povolUpozorneni() }, sirka(10))
        }
    }

    private fun nejblizsi(): String {
        val dalsi = upozorneni.nejblizsi ?: return veta(R.string.nic_v_planu)
        val kdy = Instant.ofEpochMilli(dalsi.kdy).atZone(ZoneId.systemDefault())
        val den = when (ChronoUnit.DAYS.between(LocalDate.now(), kdy.toLocalDate())) {
            0L -> veta(R.string.dnes)
            1L -> veta(R.string.zitra)
            else -> kdy.format(DateTimeFormatter.ofPattern(veta(R.string.vzor_dne), Locale.forLanguageTag(rec())))
        }
        val text = obsahPripominky(dalsi.text) ?: dalsi.text
        return veta(R.string.nejblizsi, den, kdy.format(DateTimeFormatter.ofPattern("H:mm")), text)
    }

    private fun rychle(kam: LinearLayout) = sekce(kam, R.drawable.hovor, veta(R.string.jednim_tuknutim)) {
        addView(
            popisek(veta(R.string.jednim_tuknutim_popis), 14f, barvy.tlumeny),
            sirka(8),
        )
        val plocha = getSystemService(AppWidgetManager::class.java)
        if (plocha.isRequestPinAppWidgetSupported) {
            addView(
                tlacitko(veta(R.string.pridat_na_plochu), barvy.linka) {
                    plocha.requestPinAppWidget(ComponentName(context, Widget::class.java), null, null)
                },
                sirka(12),
            )
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            addView(
                tlacitko(veta(R.string.pridat_dlazdici), barvy.linka) {
                    getSystemService(StatusBarManager::class.java).requestAddTileService(
                        ComponentName(context, Dlazdice::class.java),
                        getString(R.string.app),
                        Icon.createWithResource(context, R.drawable.mikrofon),
                        mainExecutor,
                    ) {}
                },
                sirka(10),
            )
        }
    }

    private fun displej(kam: LinearLayout) = sekce(kam, R.drawable.telefon, veta(R.string.telefon)) {
        prepinac(veta(R.string.vibrace), veta(R.string.vibrace_popis), volby.vibrace) { volby.vibrace = it }
        prepinac(
            veta(R.string.otevirat_tady),
            veta(R.string.otevirat_tady_popis),
            volby.otviratTady,
        ) { volby.otviratTady = it }
        prepinac(
            veta(R.string.na_pozadi),
            veta(R.string.na_pozadi_popis),
            volby.pozadi,
        ) {
            volby.pozadi = it
            if (it) Pozadi.spust(context) else Pozadi.vypni(context)
            if (it && !upozorneni.povolena) povolUpozorneni()
            ukaz()
        }
        if (volby.pozadi) {
            addView(
                tlacitko(veta(R.string.sporeni), barvy.linka) {
                    otevri(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                },
                sirka(10),
            )
        }
        prepinac(veta(R.string.nezhasinat), veta(R.string.nezhasinat_popis), volby.nezhasinat) { volby.nezhasinat = it }
    }

    private fun pocitac(kam: LinearLayout) = sekce(kam, R.drawable.pocitac, veta(R.string.pocitac)) {
        val pocitac = Pocitac.nacti(volby.pamet)
        addView(popisek(pocitac?.jmeno?.uppercase().orEmpty().ifEmpty { veta(R.string.pocitac_s_lunou) }, 16f, barvy.text), sirka(12))
        pocitac?.let {
            val venku = it.cestyVenku.reduceOrNull { a, b -> veta(R.string.obe_cesty, a, b) } ?: veta(R.string.jen_doma)
            addView(popisek(veta(R.string.adresa, it.adresa, venku), 13f, barvy.tlumeny))
        }
        addView(
            tlacitko(veta(R.string.smazat_z_telefonu), barvy.linka) {
                dotaz(
                    veta(R.string.smazat_rozhovor_otazka),
                    veta(R.string.smazat_z_telefonu_popis),
                    veta(R.string.smazat),
                    veta(R.string.zrusit),
                ) {
                    volby.smazanoDo = maxOf(volby.smazanoDo, intent.getLongExtra(NASTAVENI_NAPOSLEDY, 0))
                    Toast.makeText(context, veta(R.string.rozhovor_smazan), Toast.LENGTH_SHORT).show()
                }
            },
            sirka(14),
        )
        addView(
            tlacitko(veta(R.string.odpojit_od_luny), barvy.linka) {
                dotaz(
                    veta(R.string.odpojit_otazka),
                    veta(R.string.odpojit_popis),
                    veta(R.string.odpojit),
                    veta(R.string.zrusit),
                ) {
                    upozorneni.odpoj()
                    finish()
                }
            }.apply { setTextColor(barvy.chyba) },
            sirka(10),
        )
    }

    // Stavební kameny

    private fun sekce(kam: LinearLayout, obrazek: Int, jmeno: String, obsah: LinearLayout.() -> Unit) {
        kam.addView(
            nadpis(jmeno, 14f).apply {
                setTextColor(barvy.tlumeny)
                setPadding(dp(4), 0, 0, 0)
                gravity = Gravity.CENTER_VERTICAL
                compoundDrawablePadding = dp(8)
                val ikona = context.getDrawable(obrazek)?.mutate()?.apply {
                    setTint(barvy.tlumeny)
                    setBounds(0, 0, dp(20), dp(20))
                }
                setCompoundDrawablesRelative(ikona, null, null, null)
            },
            sirka(18),
        )
        kam.addView(
            sloupec().apply {
                background = pozadi(barvy.karta, 18)
                setPadding(dp(16), dp(4), dp(16), dp(16))
                obsah()
            },
            sirka(8),
        )
    }

    private fun LinearLayout.prepinac(jmeno: String, popis: String, zapnuto: Boolean, zmena: (Boolean) -> Unit) {
        val text = SpannableStringBuilder("$jmeno\n$popis").apply {
            setSpan(RelativeSizeSpan(0.82f), jmeno.length, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
            setSpan(ForegroundColorSpan(barvy.tlumeny), jmeno.length, length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        }
        addView(prepinac(text, zapnuto, zmena), sirka(8))
    }

    /** Řádek voleb vedle sebe, vybraná svítí. */
    private fun <T> LinearLayout.vyber(jmeno: String, moznosti: List<Pair<String, T>>, ted: T, zmena: (T) -> Unit) {
        addView(popisek(jmeno, 16f, barvy.text), sirka(12))
        addView(
            LinearLayout(context).apply {
                background = pozadi(barvy.pozadi, 16)
                setPadding(dp(4), dp(4), dp(4), dp(4))
                moznosti.forEach { (popis, hodnota) ->
                    val vybrana = hodnota == ted
                    addView(
                        TextView(context).apply {
                            text = popis
                            textSize = 14f
                            gravity = Gravity.CENTER
                            minHeight = dp(48)
                            isSelected = vybrana
                            setTextColor(if (vybrana) barvy.naZare else barvy.text)
                            background = tukaci(if (vybrana) barvy.zare else Color.TRANSPARENT, 13)
                            setOnClickListener { if (!vybrana) zmena(hodnota) }
                        },
                        LayoutParams(0, LayoutParams.MATCH_PARENT, 1f),
                    )
                }
            },
            sirka(8),
        )
    }

    private fun kolecko(odstin: Odstin) = View(this).apply {
        val vybrana = odstin == volby.odstin
        contentDescription = veta(odstin.jmeno)
        isSelected = vybrana
        background = GradientDrawable().apply {
            shape = GradientDrawable.OVAL
            setColor(if (barvy.tmave) odstin.natmavem else odstin.nasvetlem)
            setStroke(dp(if (vybrana) 4 else 10), if (vybrana) barvy.text else barvy.karta)
        }
        setOnClickListener {
            volby.odstin = odstin
            ukaz()
        }
    }
}
