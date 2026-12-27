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
                "Telefon posílá text i nahrávky šifrovaně jen do vašeho počítače.\nVerze ${BuildConfig.VERSION_NAME}",
                13f,
                barvy.tlumeny,
            ).apply { gravity = Gravity.CENTER },
            sirka(20),
        )
        val obsah = sloupec()
        obsah.addView(
            LinearLayout(this).apply {
                gravity = Gravity.CENTER_VERTICAL
                addView(ikona(R.drawable.zpet, "Zpět", barvy.text) { finish() })
                addView(
                    nadpis("Nastavení", 24f),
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

    private fun vzhled(kam: LinearLayout) = sekce(kam, R.drawable.motiv, "Vzhled") {
        vyber("Motiv", Motiv.entries.map { it.jmeno to it }, volby.motiv) {
            volby.motiv = it
            ukaz()
        }
        addView(popisek("Barva", 16f, barvy.text), sirka(16))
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
        vyber("Písmo v rozhovoru", listOf("Malé" to 0.88f, "Běžné" to 1f, "Větší" to 1.2f, "Velké" to 1.4f), volby.pismo) {
            volby.pismo = it
            ukaz()
        }
        addView(
            popisek("Takhle velké bude písmo.", 16f * volby.pismo, barvy.text).apply {
                background = pozadi(barvy.moje, 16)
                setPadding(dp(14), dp(8), dp(14), dp(8))
            },
            LayoutParams(LayoutParams.WRAP_CONTENT, LayoutParams.WRAP_CONTENT).apply { topMargin = dp(12) },
        )
    }

    private fun zvuk(kam: LinearLayout) = sekce(kam, R.drawable.hlas, "Hlas") {
        prepinac(
            "Plynulý rozhovor",
            "Po ťuknutí na mikrofon Luna poslouchá i po každé odpovědi. Skončí, když řeknete „to je vše“ nebo chvíli mlčíte.",
            volby.hovor,
        ) { volby.hovor = it }
        prepinac("Číst odpovědi nahlas", "Stejným hlasem, jaký má Luna u počítače.", volby.nahlas) { volby.nahlas = it }
        vyber("Rychlost řeči", listOf("0,8×" to 0.8f, "1×" to 1f, "1,2×" to 1.2f, "1,4×" to 1.4f), volby.rychlost) {
            volby.rychlost = it
            ukaz()
        }
    }

    private fun pripominky(kam: LinearLayout) = sekce(kam, R.drawable.zvonek, "Připomínky") {
        prepinac(
            "I se zavřenou aplikací",
            "Připomínky a časovače ohlásí sám telefon, i mimo domov.",
            volby.upozornovat,
        ) {
            volby.upozornovat = it
            upozorneni.naplanuj()
            ukaz()
        }
        if (!volby.upozornovat) return@sekce
        val chybi = when {
            !upozorneni.povolena -> "Telefon zatím nemá povoleno ukazovat oznámení." to "Povolit oznámení"
            !upozorneni.presna -> "Bez povolení „Budíky a připomínky“ se můžou o pár minut opozdit." to "Povolit přesný čas"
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
        val dalsi = upozorneni.nejblizsi ?: return "Nic naplánovaného."
        val kdy = Instant.ofEpochMilli(dalsi.kdy).atZone(ZoneId.systemDefault())
        val den = when (ChronoUnit.DAYS.between(LocalDate.now(), kdy.toLocalDate())) {
            0L -> "dnes"
            1L -> "zítra"
            else -> "${kdy.dayOfMonth}. ${kdy.monthValue}."
        }
        val text = dalsi.text.removePrefix(Upozorneni.PRIPOMINKA)
        return "Nejbližší $den v ${kdy.format(DateTimeFormatter.ofPattern("H:mm"))}: $text"
    }

    private fun rychle(kam: LinearLayout) = sekce(kam, R.drawable.hovor, "Mluvit jedním ťuknutím") {
        addView(
            popisek("Otevře Lunu a rovnou poslouchá. Konec věty pozná sama.", 14f, barvy.tlumeny),
            sirka(8),
        )
        val plocha = getSystemService(AppWidgetManager::class.java)
        if (plocha.isRequestPinAppWidgetSupported) {
            addView(
                tlacitko("Přidat tlačítko na plochu", barvy.linka) {
                    plocha.requestPinAppWidget(ComponentName(context, Widget::class.java), null, null)
                },
                sirka(12),
            )
        }
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            addView(
                tlacitko("Přidat dlaždici k rychlému nastavení", barvy.linka) {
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

    private fun displej(kam: LinearLayout) = sekce(kam, R.drawable.telefon, "Telefon") {
        prepinac("Vibrace", "Při otázce, připomínce a začátku nahrávání.", volby.vibrace) { volby.vibrace = it }
        prepinac(
            "Otevírat odkazy a hudbu tady",
            "I bez slov „v telefonu“. Na počítači je pak otevře „na počítači“.",
            volby.otviratTady,
        ) { volby.otviratTady = it }
        prepinac(
            "Zůstat připojená na pozadí",
            "Odpovědi a otázky přijdou jako oznámení, i když Lunu nemáte otevřenou. Spotřebuje víc baterie.",
            volby.pozadi,
        ) {
            volby.pozadi = it
            if (it) Pozadi.spust(context) else Pozadi.vypni(context)
            if (it && !upozorneni.povolena) povolUpozorneni()
            ukaz()
        }
        if (volby.pozadi) {
            addView(
                tlacitko("Spoření baterie", barvy.linka) {
                    otevri(Intent(Settings.ACTION_IGNORE_BATTERY_OPTIMIZATION_SETTINGS))
                },
                sirka(10),
            )
        }
        prepinac("Nezhasínat displej", "Dokud je Luna otevřená. Víc vybíjí baterii.", volby.nezhasinat) { volby.nezhasinat = it }
    }

    private fun pocitac(kam: LinearLayout) = sekce(kam, R.drawable.pocitac, "Počítač") {
        val pocitac = Pocitac.nacti(volby.pamet)
        addView(popisek(pocitac?.jmeno?.uppercase().orEmpty().ifEmpty { "Počítač s Lunou" }, 16f, barvy.text), sirka(12))
        pocitac?.let {
            val venku = it.cestyVenku.joinToString(" a ").ifEmpty { "jen doma" }
            addView(popisek("Adresa ${it.adresa}, mimo domov $venku", 13f, barvy.tlumeny))
        }
        addView(
            tlacitko("Smazat rozhovor z telefonu", barvy.linka) {
                dotaz(
                    "Smazat rozhovor?",
                    "Zmizí jen z telefonu. Co si Luna pamatuje, zůstane v počítači.",
                    "Smazat",
                    "Zrušit",
                ) {
                    volby.smazanoDo = maxOf(volby.smazanoDo, intent.getLongExtra(NASTAVENI_NAPOSLEDY, 0))
                    Toast.makeText(context, "Rozhovor je smazaný", Toast.LENGTH_SHORT).show()
                }
            },
            sirka(14),
        )
        addView(
            tlacitko("Odpojit od Luny", barvy.linka) {
                dotaz(
                    "Odpojit od Luny?",
                    "Příště bude potřeba telefon znovu spárovat. Ze seznamu v počítači ho odeberete v okně Luny na záložce Přehled.",
                    "Odpojit",
                    "Zrušit",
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
        contentDescription = odstin.jmeno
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
