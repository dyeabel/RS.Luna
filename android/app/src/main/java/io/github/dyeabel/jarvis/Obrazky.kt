package io.github.dyeabel.jarvis

import android.annotation.SuppressLint
import android.app.Dialog
import android.content.ClipData
import android.content.ContentResolver
import android.content.ContentValues
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Environment
import android.provider.MediaStore
import android.view.GestureDetector
import android.view.Gravity
import android.view.MotionEvent
import android.view.ScaleGestureDetector
import android.view.View
import android.view.ViewGroup.LayoutParams.MATCH_PARENT
import android.view.ViewGroup.LayoutParams.WRAP_CONTENT
import android.view.WindowInsets
import android.widget.FrameLayout
import android.widget.ImageView
import java.io.File
import java.io.IOException

/** Delší strana obrázku v paměti. Víc bodů telefon v rozhovoru ani na celé obrazovce neukáže. */
private const val NEJDELSI_OBRAZEK = 1600

/** Obrázky od Luny, dokud aplikace běží. Do galerie se dostanou, až když si o to uživatel řekne. */
class Obrazky(private val kde: Context) {
    private val slozka get() = File(kde.cacheDir, "obrazky").apply { mkdirs() }

    fun soubor(cislo: Long) = File(slozka, "luna-$cislo.png")

    /** Rozhovor se po spuštění čte znovu, staré obrázky by tu jen ležely. */
    fun uklid() {
        slozka.listFiles()?.forEach { it.delete() }
    }

    fun nacti(cislo: Long, stahni: (Long) -> ByteArray): Bitmap {
        val soubor = soubor(cislo)
        if (!soubor.exists()) {
            // Přerušené stahování nesmí nechat půl obrázku.
            val cast = File(slozka, "luna-$cislo.cast")
            cast.writeBytes(stahni(cislo))
            if (!cast.renameTo(soubor)) throw IOException("obrázek se nepodařilo uložit") // vnitřní: obrazovka řekne vlastní důvod
        }
        return ImageDecoder.decodeBitmap(ImageDecoder.createSource(soubor)) { dekoder, o, _ ->
            val (sirka, vyska) = zmensi(o.size.width, o.size.height, NEJDELSI_OBRAZEK)
            dekoder.setTargetSize(sirka, vyska)
        }
    }

    /** Uloží obrázek do složky Obrázky/Luna. Vlastní soubory tam jdou přidat bez povolení. */
    fun uloz(cislo: Long, popis: String): Uri {
        val udaje = ContentValues().apply {
            put(MediaStore.Images.Media.DISPLAY_NAME, "${jmenoObrazku(popis)}.png")
            put(MediaStore.Images.Media.MIME_TYPE, "image/png")
            put(MediaStore.Images.Media.RELATIVE_PATH, "${Environment.DIRECTORY_PICTURES}/Luna")
            put(MediaStore.Images.Media.IS_PENDING, 1)
        }
        val spravce: ContentResolver = kde.contentResolver
        val kam = spravce.insert(MediaStore.Images.Media.EXTERNAL_CONTENT_URI, udaje)
            ?: throw IOException("telefon obrázek nepřijal") // vnitřní: obrazovka řekne vlastní důvod
        try {
            val ven = spravce.openOutputStream(kam) ?: throw IOException("telefon obrázek nepřijal") // vnitřní: obrazovka řekne vlastní důvod
            ven.use { soubor(cislo).inputStream().use { obrazek -> obrazek.copyTo(it) } }
            spravce.update(kam, ContentValues().apply { put(MediaStore.Images.Media.IS_PENDING, 0) }, null, null)
        } catch (e: IOException) {
            spravce.delete(kam, null, null)
            throw e
        }
        return kam
    }

    fun sdileni(adresa: Uri): Intent {
        val co = Intent(Intent.ACTION_SEND).setType("image/png").putExtra(Intent.EXTRA_STREAM, adresa).apply {
            clipData = ClipData.newRawUri("", adresa)
            addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        }
        return Intent.createChooser(co, null)
    }
}

/** Jméno souboru podle toho, co na obrázku je. */
fun jmenoObrazku(popis: String): String {
    val jmeno = popis.map { if (it.isLetterOrDigit() || it in " -") it else ' ' }.joinToString("")
        .split(' ').filter { it.isNotEmpty() }.joinToString(" ").take(60).trim()
    return if (jmeno.isEmpty()) "Luna" else "Luna $jmeno" // vnitřní: jméno souboru
}

/** Obrázek přes celou obrazovku. Prsty ho zvětší, dvojí ťuknutí přiblíží a zase oddálí. */
@SuppressLint("ViewConstructor", "ClickableViewAccessibility")
private class Lupa(kde: Context, co: Bitmap, popis: String) : ImageView(kde) {
    private val stisk = ScaleGestureDetector(kde, object : ScaleGestureDetector.SimpleOnScaleGestureListener() {
        override fun onScale(d: ScaleGestureDetector): Boolean {
            zvetsi(scaleX * d.scaleFactor)
            return true
        }
    })
    private val tahy = GestureDetector(kde, object : GestureDetector.SimpleOnGestureListener() {
        override fun onDown(e: MotionEvent) = true

        override fun onDoubleTap(e: MotionEvent): Boolean {
            zvetsi(if (scaleX > 1f) 1f else 2.5f)
            return true
        }

        override fun onScroll(od: MotionEvent?, kam: MotionEvent, x: Float, y: Float): Boolean {
            // Událost je v souřadnicích zvětšeného obrázku.
            posun(translationX - x * scaleX, translationY - y * scaleY)
            return true
        }
    })

    init {
        setImageBitmap(co)
        contentDescription = popis
    }

    private fun zvetsi(kolik: Float) {
        scaleX = kolik.coerceIn(1f, 5f)
        scaleY = scaleX
        posun(translationX, translationY)
    }

    private fun posun(x: Float, y: Float) {
        val (vodorovne, svisle) = width * (scaleX - 1) / 2 to height * (scaleY - 1) / 2
        translationX = x.coerceIn(-vodorovne, vodorovne)
        translationY = y.coerceIn(-svisle, svisle)
    }

    override fun onTouchEvent(e: MotionEvent): Boolean {
        stisk.onTouchEvent(e)
        if (!stisk.isInProgress) tahy.onTouchEvent(e)
        return true
    }
}

fun prohlizec(kde: Context, co: Bitmap, popis: String, tlacitka: (Dialog) -> View): Dialog {
    val okno = Dialog(kde, android.R.style.Theme_Black_NoTitleBar)
    val obsah = FrameLayout(kde).apply {
        addView(Lupa(kde, co, popis), FrameLayout.LayoutParams(MATCH_PARENT, MATCH_PARENT))
        addView(tlacitka(okno), FrameLayout.LayoutParams(MATCH_PARENT, WRAP_CONTENT, Gravity.BOTTOM))
        setOnApplyWindowInsetsListener { v, okraje ->
            val kraj = okraje.getInsets(WindowInsets.Type.systemBars() or WindowInsets.Type.displayCutout())
            v.setPadding(kraj.left, kraj.top, kraj.right, kraj.bottom)
            WindowInsets.CONSUMED
        }
    }
    okno.setContentView(obsah)
    okno.show()
    return okno
}
