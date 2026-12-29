package io.github.dyeabel.jarvis

import android.content.ActivityNotFoundException
import android.graphics.Bitmap
import android.os.Handler
import android.os.Looper
import android.text.method.LinkMovementMethod
import android.text.util.Linkify
import android.view.Gravity
import android.view.View
import android.widget.ImageView
import android.widget.LinearLayout
import android.widget.LinearLayout.LayoutParams
import android.widget.ScrollView
import android.widget.Toast
import androidx.core.content.FileProvider
import org.json.JSONObject
import kotlin.concurrent.thread

/**
 * [vlozeno] je začátek textu nebo odkaz, který uživatel k větě přidal, [fotek] počet fotek
 * a [kdo] model, který odpověď zpracoval. Formátovaná odpověď se skládá z [kusy].
 */
class Zprava(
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

/** Zprávy staršího rozhovoru. Všechny dostanou stejné [id], v paměti počítače mají jiná. */
fun zpravyZHistorie(odpoved: JSONObject, id: Long): List<Zprava> {
    val vse = odpoved.optJSONArray("zpravy") ?: return emptyList()
    return List(vse.length()) { i ->
        val z = vse.getJSONObject(i)
        val kusy = z.optJSONArray("bloky")?.let { mutableListOf(Kus(0, it)) } ?: mutableListOf()
        Zprava(id, z.optString("typ"), z.optString("text"), kdo = z.optString("kdo"), kusy = kusy, obrazek = z.optLong("obrazek"))
    }
}

/** Podle téhle značky se v bublině najde text, ke kterému přibude další věta. */
const val BUBLINA = "bublina"

/** Obrazovka, na které je vidět rozhovor. */
abstract class SRozhovorem : Obrazovka() {
    protected val hlavni = Handler(Looper.getMainLooper())
    protected val obrazky by lazy { Obrazky(applicationContext) }
    protected lateinit var rozhovor: LinearLayout
    protected lateinit var posuvnik: ScrollView

    /** Stáhne obrázek od Luny a na hlavním vlákně ho předá dál. */
    protected abstract fun stahni(cislo: Long, potom: (Bitmap) -> Unit)

    protected fun pripravRozhovor() {
        rozhovor = sloupec().apply { setPadding(0, 0, 0, dp(8)) }
        posuvnik = ScrollView(this).apply {
            isFillViewport = true
            isVerticalScrollBarEnabled = false
            isVerticalFadingEdgeEnabled = true
            setFadingEdgeLength(dp(20))
            addView(rozhovor)
        }
    }

    protected fun obrazek(co: Bitmap) = ImageView(this).apply {
        setImageBitmap(co)
        scaleType = ImageView.ScaleType.CENTER_CROP
        background = pozadi(barvy.karta, 16)
        clipToOutline = true
    }

    /** Kdo odpovídá, stačí napsat jednou, i když odpověď přišla po větách. */
    protected fun bublina(zprava: Zprava, predchozi: Zprava?): View {
        if (zprava.obrazek != 0L) return platno(zprava)
        val moje = zprava.typ == "vy"
        val oznameni = zprava.typ == "oznameni"
        // Odpověď je text na celou šířku, v bublině je jen to, co řekl uživatel, a připomínky.
        val volne = !moje && !oznameni
        val vlozeno = when {
            zprava.vlozeno.isEmpty() -> ""
            jeOdkaz(zprava.vlozeno) -> "\n${zprava.vlozeno}"
            else -> "\n" + veta(R.string.citace, zprava.vlozeno.take(120) + if (zprava.vlozeno.length > 120) "…" else "")
        }
        val soubory = zprava.soubory.joinToString("") { "\n📄 $it" }
        // Po novém spuštění už telefon náhledy nemá.
        val fotky = if (zprava.fotek > zprava.nahledy.size) "\n📷 ${zprava.fotek}×" else ""
        val text = (if (oznameni) "⏰ ${zprava.text}" else zprava.text) + vlozeno + soubory + fotky
        val bublina = popisek("", 16f * volby.pismo, barvy.text).apply {
            if (volne) {
                setLineSpacing(0f, 1.25f)
                setPadding(dp(4), dp(2), dp(4), dp(2))
            } else {
                background = pozadi(if (moje) barvy.moje else barvy.karta, 20, if (oznameni) barvy.pozor else null)
                setPadding(dp(16), dp(10), dp(16), dp(10))
            }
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
            addView(popisek(kdo, 12f * volby.pismo, barvy.tlumeny).apply { setPadding(dp(4), dp(4), 0, dp(2)) })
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
                topMargin = dp(if (predchozi == null || predchozi.typ == zprava.typ) 8 else 18)
                gravity = if (moje) Gravity.END else Gravity.START
                if (moje) leftMargin = dp(48) else if (oznameni) rightMargin = dp(48)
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
            contentDescription = veta(R.string.stahuji_obrazek, zprava.text)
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
        stahni(zprava.obrazek) { obrazek ->
            obraz.setImageBitmap(obrazek)
            obraz.contentDescription = veta(R.string.obrazek, zprava.text)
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
                    tukatko(veta(R.string.zavrit)) {},
                    tukatko(veta(R.string.ulozit)) { ulozObrazek(zprava) },
                    tukatko(veta(R.string.sdilet)) { sdilejObrazek(zprava) },
                ).forEachIndexed { i, co ->
                    addView(co, LayoutParams(0, LayoutParams.WRAP_CONTENT, 1f).apply { if (i > 0) leftMargin = dp(8) })
                }
            }
        }
    }

    private fun ulozObrazek(zprava: Zprava) = thread(name = "ulozeni") {
        val slo = runCatching { obrazky.uloz(zprava.obrazek, zprava.text) }.isSuccess
        val rekni = if (slo) veta(R.string.obrazek_ulozen) else veta(R.string.obrazek_neulozen)
        hlavni.post { if (!isDestroyed) Toast.makeText(this, rekni, Toast.LENGTH_LONG).show() }
    }

    private fun sdilejObrazek(zprava: Zprava) = try {
        startActivity(obrazky.sdileni(FileProvider.getUriForFile(this, "$packageName.fotka", obrazky.soubor(zprava.obrazek))))
    } catch (_: ActivityNotFoundException) {
        Toast.makeText(this, veta(R.string.obrazek_neprevzat), Toast.LENGTH_LONG).show()
    }

    protected fun odpoved(zprava: Zprava) = slozOdpoved(zprava.kusy, barvy, ::dp)

    protected fun dolu() = posuvnik.post { posuvnik.fullScroll(View.FOCUS_DOWN) }
}
