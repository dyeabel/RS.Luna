package io.github.dyeabel.jarvis

import android.app.Activity
import android.app.SearchManager
import android.content.ActivityNotFoundException
import android.content.Intent
import android.content.pm.ResolveInfo
import android.media.AudioManager
import android.net.Uri
import android.provider.MediaStore
import android.view.KeyEvent
import org.json.JSONObject
import java.text.Normalizer

/** Služby, které umí hledat i na webu, když jejich aplikace v telefonu není. */
private val NA_WEBU = mapOf(
    "Spotify" to ("https://open.spotify.com" to "https://open.spotify.com/search/"),
    "YouTube" to ("https://www.youtube.com" to "https://www.youtube.com/results?search_query="),
    "YouTube Music" to ("https://music.youtube.com" to "https://music.youtube.com/search?q="),
)

/** Bez velikosti písmen, háčků a mezer, jméno aplikace přišlo z přepisu řeči. */
fun zjednodus(jmeno: String): String = Normalizer.normalize(jmeno.lowercase(), Normalizer.Form.NFD)
    .filter { it.isLetterOrDigit() }

/** Vybere aplikaci podle jména: přesnou shodu, jinak nejkratší název, který jím začíná. */
fun <T> vyberAplikaci(jmeno: String, vsechny: List<Pair<String, T>>): T? {
    val hledana = zjednodus(jmeno).ifEmpty { return null }
    val nazvy = vsechny.map { (nazev, co) -> zjednodus(nazev) to co }
    return (nazvy.find { it.first == hledana } ?: nazvy.filter { it.first.startsWith(hledana) }.minByOrNull { it.first.length })
        ?.second
}

/** Otevírá odkazy a aplikace, o které si uživatel u Jarvise řekl. */
class Otevirani(private val kde: Activity) {
    /** Vrátí, proč to nejde, nebo nic. */
    fun proved(zprava: JSONObject): String? {
        val text = zprava.optString("text")
        return when (zprava.optString("co")) {
            "odkaz" -> odkaz(text)
            "aplikace" -> aplikace(text)
            "hudba" -> hudba(text, zprava.takeUnless { it.isNull("aplikace") }?.optString("aplikace"))
            "klavesa" -> klavesa(text)
            else -> "Tohle umí až novější verze aplikace"
        }
    }

    private fun odkaz(adresa: String): String? {
        val kam = Uri.parse(adresa)
        // Jiné druhy odkazů umí v telefonu i volat nebo měnit nastavení.
        if (kam.scheme != "https" && kam.scheme != "http") return "Tenhle odkaz neotevřu"
        return spust(Intent(Intent.ACTION_VIEW, kam).addCategory(Intent.CATEGORY_BROWSABLE), "Odkaz nemá co otevřít")
    }

    private fun najdi(jmeno: String): ResolveInfo? {
        val vsechny = kde.packageManager
            .queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
        return vyberAplikaci(jmeno, vsechny.map { it.loadLabel(kde.packageManager).toString() to it })
    }

    private fun aplikace(jmeno: String): String? {
        val balik = najdi(jmeno)?.activityInfo?.packageName
            ?: return NA_WEBU[jmeno]?.let { odkaz(it.first) } ?: "Aplikaci $jmeno v telefonu nevidím"
        val okno = kde.packageManager.getLaunchIntentForPackage(balik) ?: return "$jmeno se otevřít nedá"
        return spust(okno, "$jmeno se otevřít nedá")
    }

    private fun hudba(co: String, kym: String?): String? {
        val prehraj = Intent(MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH)
            .putExtra(MediaStore.EXTRA_MEDIA_FOCUS, "vnd.android.cursor.item/*")
            .putExtra(SearchManager.QUERY, co)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (kym == null) {
            // Když přehrávačů umí hledat víc, nechá vybrat telefon.
            if (spust(prehraj, "") == null) return null
            return if (co.isEmpty()) "Hudební aplikaci v telefonu nevidím" else hledejNaWebu("YouTube", co)
        }
        val balik = najdi(kym)?.activityInfo?.packageName
        if (balik != null) {
            if (spust(prehraj.setPackage(balik), "") == null) return null
            if (co.isEmpty()) return aplikace(kym)
        }
        return hledejNaWebu(kym, co)
    }

    /** Odkaz služby otevře její aplikace, a když v telefonu není, prohlížeč. */
    private fun hledejNaWebu(sluzba: String, co: String): String? {
        val (uvod, hledani) = NA_WEBU[sluzba] ?: return "Aplikaci $sluzba v telefonu nevidím"
        return odkaz(if (co.isEmpty()) uvod else hledani + Uri.encode(co))
    }

    private fun klavesa(ktera: String): String? {
        val kod = when (ktera) {
            "play_pause" -> KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE
            "next" -> KeyEvent.KEYCODE_MEDIA_NEXT
            "previous" -> KeyEvent.KEYCODE_MEDIA_PREVIOUS
            else -> return "Tohle umí až novější verze aplikace"
        }
        val zvuk = kde.getSystemService(AudioManager::class.java)
        listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).forEach { zvuk.dispatchMediaKeyEvent(KeyEvent(it, kod)) }
        return null
    }

    private fun spust(co: Intent, jinak: String): String? = try {
        kde.startActivity(co)
        null
    } catch (_: ActivityNotFoundException) {
        jinak
    } catch (_: SecurityException) {
        jinak
    }
}
