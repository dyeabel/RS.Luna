package io.github.dyeabel.jarvis

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
import android.graphics.drawable.ColorDrawable
import android.graphics.drawable.GradientDrawable
import android.graphics.drawable.InsetDrawable
import android.graphics.drawable.RippleDrawable
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.Settings
import android.view.View
import android.view.WindowInsets
import android.view.WindowInsetsController
import android.widget.Button
import android.widget.EditText
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast
import org.json.JSONObject
import java.util.Locale

/** Číslo žádosti o povolení oznámení. */
const val POVOLIT_UPOZORNENI = 2

enum class Motiv(val jmeno: Int) {
    TMAVY(R.string.motiv_tmavy),
    SVETLY(R.string.motiv_svetly),
    TELEFON(R.string.podle_telefonu),
}

/** Barva, kterou Luna svítí. Na světlém pozadí musí být tmavší, aby šla přečíst. */
enum class Odstin(val jmeno: Int, val natmavem: Int, val nasvetlem: Int) {
    MODRA(R.string.modra, 0xFF70BEF0.toInt(), 0xFF0B6E94.toInt()),
    ZELENA(R.string.zelena, 0xFF5FE3A1.toInt(), 0xFF1B7A4B.toInt()),
    FIALOVA(R.string.fialova, 0xFFB9A2FF.toInt(), 0xFF6A4FC4.toInt()),
    RUZOVA(R.string.ruzova, 0xFFFF9EC4.toInt(), 0xFFB03A73.toInt()),
}

/** Teplé neutrální barvy, stejné jako v okně u počítače (`src/gui.rs`). */
class Barvy(val tmave: Boolean, odstin: Odstin) {
    val zare = if (tmave) odstin.natmavem else odstin.nasvetlem
    val pozadi = barva(0xFF262624, 0xFFFAF9F5)
    val karta = barva(0xFF30302E, 0xFFFFFFFF)
    val moje = barva(0xFF141413, 0xFFEFECE2)
    val linka = barva(0xFF484743, 0xFFDDD9CD)
    val text = barva(0xFFF0EEE6, 0xFF262624)
    val tlumeny = barva(0xFFA8A59B, 0xFF66635B)
    val chyba = barva(0xFFFF8A80, 0xFFB3261E)
    val pozor = barva(0xFFFFC857, 0xFF8A5A00)

    /** Písmo na výrazném tlačítku. */
    val naZare = barva(0xFF1F1E1D, 0xFFFFFFFF)

    private fun barva(natmavem: Long, nasvetlem: Long) = (if (tmave) natmavem else nasvetlem).toInt()
}

fun smichej(horni: Int, dolni: Int, kolik: Float): Int {
    fun cast(a: Int, b: Int) = (a * kolik + b * (1 - kolik)).toInt()
    return Color.rgb(
        cast(Color.red(horni), Color.red(dolni)),
        cast(Color.green(horni), Color.green(dolni)),
        cast(Color.blue(horni), Color.blue(dolni)),
    )
}

fun pruhledna(barva: Int, kolik: Float) = (barva and 0xFFFFFF) or ((255 * kolik).toInt() shl 24)

/** Společný základ obrazovek: barvy podle nastavení a stavební kameny. */
abstract class Obrazovka : Activity() {
    protected val volby by lazy { Volby(this) }
    protected val upozorneni by lazy { Upozorneni(this) }
    protected lateinit var barvy: Barvy
        private set

    /** Texty v jazyce aplikace. Platí do dalšího překreslení. */
    private var texty: Context? = null

    /** Podoba, ve které je obrazovka právě nakreslená. */
    private var nakresleno: List<Any>? = null

    protected abstract fun ukaz()

    private fun texty() = texty ?: vJazyce().also { texty = it }

    fun veta(id: Int, vararg udaje: Any): String = texty().getString(id, *udaje)

    /** Věta s číslem ve správném tvaru. */
    protected fun pocet(id: Int, kolik: Int): String = texty().resources.getQuantityString(id, kolik, kolik)

    protected val jazyk: Locale get() = Locale.forLanguageTag(rec())

    @Suppress("DEPRECATION") // Od Androidu 15 to platí samo, starší to potřebují.
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.setDecorFitsSystemWindows(false)
    }

    override fun onConfigurationChanged(nova: Configuration) {
        super.onConfigurationChanged(nova)
        prekresliPriZmene()
    }

    /** Překreslí obrazovku, když se od minula změnil vzhled nebo otočil telefon. */
    protected open fun prekresliPriZmene() {
        if (nakresleno != podoba()) ukaz()
    }

    private fun podoba() = volby.podoba + listOf(rec(), jeTmave(), nalezato())

    protected fun nalezato() = resources.configuration.orientation == Configuration.ORIENTATION_LANDSCAPE

    private fun jeTmave() = when (volby.motiv) {
        Motiv.TMAVY -> true
        Motiv.SVETLY -> false
        Motiv.TELEFON ->
            resources.configuration.uiMode and Configuration.UI_MODE_NIGHT_MASK == Configuration.UI_MODE_NIGHT_YES
    }

    protected fun pripravBarvy() {
        val tmave = jeTmave()
        barvy = Barvy(tmave, volby.odstin)
        nakresleno = podoba()
        texty = vJazyce()
        window.setBackgroundDrawable(ColorDrawable(barvy.pozadi))
        val svetle = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
            WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        window.decorView.windowInsetsController?.setSystemBarsAppearance(if (tmave) 0 else svetle, svetle)
    }

    /** Nechá volné místo pro lišty telefonu a klávesnici. */
    protected fun odsad(co: View) {
        co.setOnApplyWindowInsetsListener { v, okraje ->
            val kraj = okraje.getInsets(
                WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime(),
            )
            v.setPadding(kraj.left + dp(16), kraj.top + dp(8), kraj.right + dp(16), kraj.bottom + dp(8))
            WindowInsets.CONSUMED
        }
        setContentView(co)
        co.requestApplyInsets()
    }

    /** Postupně si řekne o všechno, co připomínky se zavřenou aplikací potřebují. */
    protected fun povolUpozorneni() {
        if (!upozorneni.povolena) {
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU &&
                checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED
            ) {
                requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), POVOLIT_UPOZORNENI)
            } else {
                otevriNastaveniOznameni()
            }
        } else if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && !upozorneni.presna) {
            otevri(Intent(Settings.ACTION_REQUEST_SCHEDULE_EXACT_ALARM, Uri.parse("package:$packageName")))
        }
    }

    protected fun otevriNastaveniOznameni() =
        otevri(Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName))

    /** Spravovaný telefon nemusí každou obrazovku nastavení mít. */
    protected fun otevri(co: Intent) {
        try {
            startActivity(co)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, veta(R.string.povolte_v_nastaveni), Toast.LENGTH_LONG).show()
        }
    }

    override fun onRequestPermissionsResult(kod: Int, povoleni: Array<out String>, vysledky: IntArray) {
        super.onRequestPermissionsResult(kod, povoleni, vysledky)
        if (kod == POVOLIT_UPOZORNENI && vysledky.firstOrNull() == PackageManager.PERMISSION_GRANTED) povolUpozorneni()
    }

    protected fun dp(kolik: Int) = (kolik * resources.displayMetrics.density).toInt()

    protected fun sloupec() = LinearLayout(this).apply { orientation = LinearLayout.VERTICAL }

    protected fun sirka(nad: Int) =
        LayoutParams(LayoutParams.MATCH_PARENT, LayoutParams.WRAP_CONTENT).apply { topMargin = dp(nad) }

    protected fun popisek(text: String, velikost: Float, barva: Int) = TextView(this).apply {
        this.text = text
        textSize = velikost
        setTextColor(barva)
        setLineSpacing(0f, 1.15f)
    }

    /** Velké nadpisy jsou patkové jako v okně u počítače. */
    protected fun nadpis(text: String, velikost: Float) = popisek(text, velikost, barvy.text).apply {
        typeface = Typeface.create(if (velikost >= 18f) "serif" else "sans-serif-medium", Typeface.NORMAL)
        isAccessibilityHeading = true
    }

    protected fun pozadi(barva: Int, roh: Int, obrys: Int? = null) = GradientDrawable().apply {
        setColor(barva)
        cornerRadius = dp(roh).toFloat()
        obrys?.let { setStroke(dp(1), it) }
    }

    /** Pozadí, které po ťuknutí problikne. */
    protected fun tukaci(barva: Int, roh: Int, obrys: Int? = null) =
        RippleDrawable(ColorStateList.valueOf(pruhledna(barvy.text, 0.2f)), pozadi(barva, roh, obrys), pozadi(Color.WHITE, roh))

    protected fun tlacitko(text: String, barva: Int, akce: () -> Unit) = Button(this).apply {
        this.text = text
        isAllCaps = false
        textSize = 16f
        stateListAnimator = null
        setTextColor(if (barva == barvy.zare || barva == barvy.pozor) barvy.naZare else barvy.text)
        background = tukaci(barva, 16)
        minHeight = dp(52)
        setPadding(dp(18), dp(12), dp(18), dp(12))
        setOnClickListener { akce() }
    }

    protected fun ikona(obrazek: Int, popis: String, barva: Int, akce: () -> Unit) = ImageButton(this).apply {
        setImageResource(obrazek)
        imageTintList = ColorStateList.valueOf(barva)
        contentDescription = popis
        background = tukaci(Color.TRANSPARENT, 24)
        layoutParams = LayoutParams(dp(48), dp(48))
        setOnClickListener { akce() }
    }

    protected val druhOkna
        get() = if (barvy.tmave) android.R.style.Theme_Material_Dialog_Alert else android.R.style.Theme_Material_Light_Dialog_Alert

    protected fun nabidka(moznosti: List<Pair<String, () -> Unit>>) {
        AlertDialog.Builder(this, druhOkna)
            .setItems(moznosti.map { it.first }.toTypedArray()) { _, ktera -> moznosti[ktera].second() }
            .show()
            .window?.setBackgroundDrawable(InsetDrawable(pozadi(barvy.karta, 24), dp(20)))
    }

    protected fun dotaz(titul: String, text: String, ano: String, ne: String, akce: () -> Unit) {
        val okno = AlertDialog.Builder(this, druhOkna)
            .setTitle(titul)
            .setMessage(text)
            .setPositiveButton(ano) { _, _ -> akce() }
            .setNegativeButton(ne, null)
            .show()
        okno.window?.setBackgroundDrawable(
            InsetDrawable(pozadi(barvy.karta, 24), dp(20)),
        )
        okno.getButton(AlertDialog.BUTTON_POSITIVE).setTextColor(barvy.zare)
        okno.getButton(AlertDialog.BUTTON_NEGATIVE).setTextColor(barvy.tlumeny)
    }

    /** Okno s vlastním obsahem. Tlačítka ho sama nezavřou, akce jim dá ten, kdo ho otevřel. */
    protected fun okno(titul: String, obsah: View, ano: String, navic: String?): AlertDialog {
        val okno = AlertDialog.Builder(this, druhOkna)
            .setTitle(titul)
            .setView(obsah)
            .setPositiveButton(ano, null)
            .setNegativeButton(veta(R.string.zrusit), null)
            .apply { navic?.let { setNeutralButton(it, null) } }
            .show()
        okno.window?.setBackgroundDrawable(InsetDrawable(pozadi(barvy.karta, 24), dp(12)))
        okno.getButton(AlertDialog.BUTTON_POSITIVE).setTextColor(barvy.zare)
        okno.getButton(AlertDialog.BUTTON_NEGATIVE).setTextColor(barvy.tlumeny)
        okno.getButton(AlertDialog.BUTTON_NEUTRAL)?.setTextColor(barvy.chyba)
        return okno
    }

    /** Co jde s dřívějším rozhovorem udělat, stejně jako v okně u počítače. */
    protected fun moznostiRozhovoru(ktery: Long, nazev: String, pripnuto: Boolean, zmen: (JSONObject) -> Unit) = nabidka(
        listOf(
            (if (pripnuto) veta(R.string.odepnout) else veta(R.string.pripnout)) to {
                zmen(JSONObject().put("pripni", JSONObject().put("id", ktery).put("ano", !pripnuto)))
            },
            veta(R.string.prejmenovat) to {
                prejmenuj(nazev) { zmen(JSONObject().put("prejmenuj", JSONObject().put("id", ktery).put("nazev", it))) }
            },
            veta(R.string.smazat_rozhovor) to {
                dotaz(
                    veta(R.string.smazat_rozhovor_otazka),
                    veta(R.string.smazat_vsude, nazev),
                    veta(R.string.smazat),
                    veta(R.string.nechat),
                ) {
                    zmen(JSONObject().put("smaz", ktery))
                }
            },
        ),
    )

    private fun prejmenuj(nazev: String, uloz: (String) -> Unit) {
        val pole = EditText(this).apply {
            setText(nazev)
            hint = veta(R.string.nazev_vymysli)
            isSingleLine = true
            setTextColor(barvy.text)
            setHintTextColor(barvy.tlumeny)
            backgroundTintList = ColorStateList.valueOf(barvy.zare)
            selectAll()
        }
        val obsah = sloupec().apply {
            setPadding(dp(22), dp(8), dp(22), 0)
            addView(pole, sirka(0))
        }
        val okno = okno(veta(R.string.prejmenovat_rozhovor), obsah, veta(R.string.ulozit), null)
        okno.getButton(AlertDialog.BUTTON_POSITIVE).setOnClickListener {
            okno.dismiss()
            uloz(pole.text.toString().trim())
        }
        pole.requestFocus()
    }

    protected fun prepinac(text: CharSequence, zapnuto: Boolean, zmena: (Boolean) -> Unit) = Switch(this).apply {
        val stavy = arrayOf(intArrayOf(android.R.attr.state_checked), intArrayOf())
        this.text = text
        textSize = 16f
        setTextColor(barvy.text)
        setLineSpacing(0f, 1.1f)
        minHeight = dp(56)
        switchPadding = dp(16)
        isChecked = zapnuto
        thumbTintList = ColorStateList(stavy, intArrayOf(barvy.zare, barvy.tlumeny))
        trackTintList = ColorStateList(stavy, intArrayOf(barvy.zare, barvy.tlumeny))
        setOnCheckedChangeListener { _, ted -> zmena(ted) }
    }
}
