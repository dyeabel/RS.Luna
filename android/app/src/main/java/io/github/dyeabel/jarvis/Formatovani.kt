package io.github.dyeabel.jarvis

import android.graphics.Typeface
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.style.BackgroundColorSpan
import android.text.style.ForegroundColorSpan
import android.text.style.LeadingMarginSpan
import android.text.style.QuoteSpan
import android.text.style.RelativeSizeSpan
import android.text.style.StyleSpan
import android.text.style.TabStopSpan
import android.text.style.TypefaceSpan
import android.text.style.URLSpan
import org.json.JSONArray
import org.json.JSONObject

/**
 * Kus odpovědi, který počítač poslal najednou. Značky už rozebral počítač, tady se jen kreslí.
 * [novy] je počet nových řádků před kusem, nula znamená pokračování věty.
 */
class Kus(val novy: Int, val bloky: JSONArray)

/** Složí odpověď z kusů do jednoho textu se styly. */
fun slozOdpoved(kusy: List<Kus>, barvy: Barvy, dp: (Int) -> Int): SpannableStringBuilder {
    val ven = SpannableStringBuilder()

    fun styl(od: Int, vararg styly: Any) = styly.forEach { ven.setSpan(it, od, ven.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE) }

    fun radek(kousky: JSONArray) = kousky.objekty().forEach { k ->
        val od = ven.length
        ven.append(k.optString("t"))
        if (k.optBoolean("b")) styl(od, StyleSpan(Typeface.BOLD))
        if (k.optBoolean("i")) styl(od, StyleSpan(Typeface.ITALIC))
        if (k.optBoolean("k")) styl(od, TypefaceSpan("monospace"), RelativeSizeSpan(0.9f), BackgroundColorSpan(barvy.pozadi))
        val adresa = k.optString("url")
        if (jeOdkaz(adresa)) styl(od, URLSpan(adresa))
    }

    fun novyRadek(kolik: Int) {
        if (ven.isEmpty() || kolik == 0) return
        ven.append("\n")
        if (kolik > 1) {
            val od = ven.length
            ven.append("\n")
            styl(od, RelativeSizeSpan(0.5f))
        }
    }

    // Na úzké obrazovce se tabulka čte líp po řádcích: první buňka a pod ní zbytek se záhlavím.
    fun tabulka(radky: JSONArray) {
        val zahlavi = radky.optJSONArray(0) ?: return
        for (i in 1 until radky.length()) {
            val bunky = radky.getJSONArray(i)
            novyRadek(if (i == 1) 0 else 2)
            for (j in 0 until bunky.length()) {
                if (j > 0) novyRadek(1)
                val od = ven.length
                if (j > 0) {
                    zahlavi.optJSONArray(j)?.let {
                        radek(it)
                        ven.append(": ")
                        styl(od, ForegroundColorSpan(barvy.tlumeny))
                    }
                }
                radek(bunky.getJSONArray(j))
                if (j == 0) styl(od, StyleSpan(Typeface.BOLD)) else styl(od, LeadingMarginSpan.Standard(dp(12)))
            }
        }
    }

    for (kus in kusy) {
        if (kus.novy > 0) novyRadek(kus.novy) else if (ven.isNotEmpty()) ven.append(" ")
        var mezera = false
        kus.bloky.objekty().forEachIndexed { i, blok ->
            val druh = blok.optString("druh")
            if (druh == "mezera") {
                mezera = true
                return@forEachIndexed
            }
            if (i > 0) novyRadek(if (mezera) 2 else 1)
            mezera = false
            val od = ven.length
            when (druh) {
                "nadpis" -> {
                    radek(blok.getJSONArray("radek"))
                    styl(od, StyleSpan(Typeface.BOLD), RelativeSizeSpan(1.1f))
                }
                "polozka" -> {
                    val okraj = dp(18) * blok.optInt("uroven")
                    ven.append(blok.optString("znak"))
                    styl(od, ForegroundColorSpan(barvy.zare))
                    ven.append("\t")
                    radek(blok.getJSONArray("radek"))
                    styl(od, LeadingMarginSpan.Standard(okraj, okraj + dp(20)), TabStopSpan.Standard(dp(20)))
                }
                "citace" -> {
                    radek(blok.getJSONArray("radek"))
                    styl(od, QuoteSpan(barvy.zare), LeadingMarginSpan.Standard(dp(6)), ForegroundColorSpan(barvy.tlumeny))
                }
                "kod" -> {
                    ven.append(blok.optString("text"))
                    styl(od, TypefaceSpan("monospace"), RelativeSizeSpan(0.86f), BackgroundColorSpan(barvy.pozadi), LeadingMarginSpan.Standard(dp(8)))
                }
                "tabulka" -> tabulka(blok.getJSONArray("radky"))
                else -> radek(blok.getJSONArray("radek"))
            }
        }
    }
    return ven
}

private fun JSONArray.objekty(): List<JSONObject> = List(length()) { getJSONObject(it) }
