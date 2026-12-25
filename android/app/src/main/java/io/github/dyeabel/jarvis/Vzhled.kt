package io.github.dyeabel.jarvis

import android.Manifest
import android.app.Activity
import android.app.AlertDialog
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.PackageManager
import android.content.res.ColorStateList
import android.content.res.Configuration
import android.graphics.Color
import android.graphics.Typeface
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
import android.widget.ImageButton
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.Switch
import android.widget.TextView
import android.widget.Toast

/** Číslo žádosti o povolení oznámení. */
const val POVOLIT_UPOZORNENI = 2

enum class Motiv(val jmeno: String) { TMAVY("Tmavý"), SVETLY("Světlý"), TELEFON("Podle telefonu") }

/** Barva, kterou Luna svítí. Na světlém pozadí musí být tmavší, aby šla přečíst. */
enum class Odstin(val jmeno: String, val natmavem: Int, val nasvetlem: Int) {
    MODRA("Modrá", 0xFF5CD6FF.toInt(), 0xFF0B6E94.toInt()),
    ZELENA("Zelená", 0xFF5FE3A1.toInt(), 0xFF1B7A4B.toInt()),
    FIALOVA("Fialová", 0xFFB9A2FF.toInt(), 0xFF6A4FC4.toInt()),
    RUZOVA("Růžová", 0xFFFF9EC4.toInt(), 0xFFB03A73.toInt()),
}

class Barvy(val tmave: Boolean, odstin: Odstin) {
    val zare = if (tmave) odstin.natmavem else odstin.nasvetlem
    val pozadi = barva(0xFF0B111A, 0xFFF5F8FC)
    val pozadiDole = smichej(zare, barva(0xFF101B29, 0xFFE4ECF5), 0.06f)
    val karta = barva(0xFF1B2533, 0xFFFFFFFF)
    val moje = smichej(zare, barva(0xFF101A26, 0xFFFFFFFF), if (tmave) 0.3f else 0.2f)
    val linka = barva(0xFF2B394B, 0xFFD3DDE8)
    val text = barva(0xFFEBF0F6, 0xFF17202C)
    val tlumeny = barva(0xFF9AA9BB, 0xFF566475)
    val chyba = barva(0xFFFF8A80, 0xFFB3261E)
    val pozor = barva(0xFFFFC857, 0xFF8A5A00)

    /** Písmo na výrazném tlačítku. */
    val naZare = barva(0xFF0B111A, 0xFFFFFFFF)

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

    /** Podoba, ve které je obrazovka právě nakreslená. */
    private var nakresleno: List<Any>? = null

    protected abstract fun ukaz()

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

    private fun podoba() = volby.podoba + listOf(jeTmave(), nalezato())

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
        window.setBackgroundDrawable(
            GradientDrawable(GradientDrawable.Orientation.TOP_BOTTOM, intArrayOf(barvy.pozadi, barvy.pozadiDole)),
        )
        val svetle = WindowInsetsController.APPEARANCE_LIGHT_STATUS_BARS or
            WindowInsetsController.APPEARANCE_LIGHT_NAVIGATION_BARS
        window.decorView.windowInsetsController?.setSystemBarsAppearance(if (tmave) 0 else svetle, svetle)
    }

    /** Nechá volné místo pro lišty telefonu a klávesnici. */
    protected fun odsad(co: View, zmena: (WindowInsets) -> Unit = {}) {
        co.setOnApplyWindowInsetsListener { v, okraje ->
            val kraj = okraje.getInsets(
                WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout() or WindowInsets.Type.ime(),
            )
            v.setPadding(kraj.left + dp(16), kraj.top + dp(8), kraj.right + dp(16), kraj.bottom + dp(8))
            zmena(okraje)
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
    private fun otevri(co: Intent) {
        try {
            startActivity(co)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(this, "Povolte to v nastavení telefonu", Toast.LENGTH_LONG).show()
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

    protected fun nadpis(text: String, velikost: Float) = popisek(text, velikost, barvy.text).apply {
        typeface = Typeface.create("sans-serif-medium", Typeface.NORMAL)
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
        background = tukaci(barva, 26)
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
            .setNegativeButton("Zrušit", null)
            .apply { navic?.let { setNeutralButton(it, null) } }
            .show()
        okno.window?.setBackgroundDrawable(InsetDrawable(pozadi(barvy.karta, 24), dp(12)))
        okno.getButton(AlertDialog.BUTTON_POSITIVE).setTextColor(barvy.zare)
        okno.getButton(AlertDialog.BUTTON_NEGATIVE).setTextColor(barvy.tlumeny)
        okno.getButton(AlertDialog.BUTTON_NEUTRAL)?.setTextColor(barvy.chyba)
        return okno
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
