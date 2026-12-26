package io.github.dyeabel.jarvis

import android.animation.ValueAnimator
import android.annotation.SuppressLint
import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.RadialGradient
import android.graphics.Shader
import android.os.SystemClock
import android.view.View

/**
 * Svítící srpek Luny v prstenci. Hýbe se, jen když Luna pracuje nebo poslouchá, jinak nic nekreslí.
 *
 * S [obrazek] uprostřed slouží jako tlačítko.
 */
@SuppressLint("ViewConstructor") // Vzniká jen z kódu.
class Reaktor(kde: Context, private val barvy: Barvy, obrazek: Int? = null) : View(kde) {
    enum class Stav { KLID, MIMO, PRACUJE, POSLOUCHA }

    var stav = Stav.KLID
        set(v) {
            field = v
            invalidate()
        }

    /** Tlačítko ustoupí jinému, které je zrovna důležitější. */
    var stranou = false
        set(v) {
            field = v
            invalidate()
        }

    /** Odkud brát hlasitost mikrofonu, dokud poslouchá. */
    var hlasitost: () -> Float = { 0f }

    private val stetec = Paint(Paint.ANTI_ALIAS_FLAG)
    private val ikona = obrazek?.let { kde.getDrawable(it)?.mutate() }
    private val srpek = if (obrazek == null) kde.getDrawable(R.drawable.upozorneni)?.mutate() else null
    private var zar: Shader? = null
    private var zarBarva = 0
    private var hladina = 0f

    init {
        importantForAccessibility = IMPORTANT_FOR_ACCESSIBILITY_NO
    }

    override fun onSizeChanged(sirka: Int, vyska: Int, drive: Int, driveVyska: Int) {
        zar = null
    }

    override fun onDraw(platno: Canvas) {
        val x = width / 2f
        val y = height / 2f
        val polomer = minOf(x, y)
        val barva = when (stav) {
            Stav.MIMO -> barvy.tlumeny
            Stav.POSLOUCHA -> barvy.pozor
            else -> barvy.zare
        }
        hladina = if (stav == Stav.POSLOUCHA) hladina + (hlasitost() - hladina) * 0.3f else 0f

        // Klidné tlačítko nesvítí, záře patří tomu, co se děje.
        if (stav != Stav.MIMO && (ikona == null || stav != Stav.KLID)) {
            if (zar == null || zarBarva != barva) {
                zarBarva = barva
                zar = RadialGradient(x, y, polomer, pruhledna(barva, 0.45f), pruhledna(barva, 0f), Shader.TileMode.CLAMP)
            }
            stetec.style = Paint.Style.FILL
            stetec.color = barva
            stetec.shader = zar
            stetec.alpha = if (stav == Stav.KLID) 170 else 255
            platno.drawCircle(x, y, polomer, stetec)
            stetec.shader = null
        }

        if (ikona == null) {
            srpek?.apply {
                val pul = (polomer * 0.42f).toInt()
                setTint(if (stav == Stav.MIMO) barva else smichej(barva, barvy.text, 0.35f))
                setBounds(x.toInt() - pul, y.toInt() - pul, x.toInt() + pul, y.toInt() + pul)
                draw(platno)
            }
        } else {
            val vedlejsi = stranou && stav == Stav.KLID
            ikona.setTint(if (vedlejsi) barvy.text else barvy.naZare)
            stetec.style = Paint.Style.FILL
            stetec.color = if (vedlejsi) barvy.linka else barva
            platno.drawCircle(x, y, polomer * 0.7f, stetec)
            val pul = (polomer * 0.36f).toInt()
            ikona.setBounds(x.toInt() - pul, y.toInt() - pul, x.toInt() + pul, y.toInt() + pul)
            ikona.draw(platno)
        }

        if (ikona != null && stav == Stav.KLID) return
        val prstenec = polomer * if (ikona == null) 0.68f else 0.78f + 0.18f * hladina
        val tloustka = polomer * if (ikona == null) 0.07f else 0.05f
        if (stav == Stav.PRACUJE) {
            kruh(platno, x, y, prstenec, tloustka, pruhledna(barva, 0.25f))
            stetec.color = barva
            stetec.strokeCap = Paint.Cap.ROUND
            val uhel = SystemClock.uptimeMillis() % 1200 * 360 / 1200f
            platno.drawArc(x - prstenec, y - prstenec, x + prstenec, y + prstenec, uhel, 100f, false, stetec)
        } else {
            kruh(platno, x, y, prstenec, tloustka, pruhledna(barva, if (ikona == null) 1f else 0.6f))
        }

        if ((stav == Stav.PRACUJE || stav == Stav.POSLOUCHA) && ValueAnimator.areAnimatorsEnabled()) {
            postInvalidateOnAnimation()
        }
    }

    private fun kruh(platno: Canvas, x: Float, y: Float, polomer: Float, tloustka: Float, barva: Int) {
        stetec.style = Paint.Style.STROKE
        stetec.strokeWidth = tloustka
        stetec.color = barva
        platno.drawCircle(x, y, polomer, stetec)
    }
}
