package io.github.dyeabel.jarvis

import android.app.SearchManager
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.content.pm.ResolveInfo
import android.media.AudioManager
import android.net.Uri
import android.provider.AlarmClock
import android.provider.MediaStore
import android.view.KeyEvent
import org.json.JSONObject
import java.text.Normalizer

/** Služby, které umí hledat i na webu, když jejich aplikace v telefonu není. */
private val NA_WEBU = mapOf(
    "Spotify" to ("https://open.spotify.com" to "https://open.spotify.com/search/"),
    "YouTube" to ("https://www.youtube.com" to "https://www.youtube.com/results?search_query="),
    "YouTube Music" to ("https://music.youtube.com" to "https://music.youtube.com/search?q="), // vnitřní: jméno služby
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

/** Dny čísluje Android od neděle: 1 až 7. Žádný den znamená jednou. */
fun platnyBudik(hodina: Int, minuta: Int, dny: List<Int>): Boolean =
    hodina in 0..23 && minuta in 0..59 && dny.all { it in 1..7 }

/** Nejvýš den, víc neumí ani Luna. */
fun platnyCasovac(sekund: Int): Boolean = sekund in 1..86_400

/** Tlačítko přehrávače. Okno k němu není potřeba, jde i na pozadí. Vrátí, proč to nejde, nebo nic. */
fun klavesa(kde: Context, ktera: String): String? {
    val kod = when (ktera) {
        "play_pause" -> KeyEvent.KEYCODE_MEDIA_PLAY_PAUSE
        "next" -> KeyEvent.KEYCODE_MEDIA_NEXT
        "previous" -> KeyEvent.KEYCODE_MEDIA_PREVIOUS
        else -> return kde.slozVetu(Veta(R.string.umi_novejsi))
    }
    val zvuk = kde.getSystemService(AudioManager::class.java)
    listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP).forEach { zvuk.dispatchMediaKeyEvent(KeyEvent(it, kod)) }
    return null
}

/** Otevírá odkazy a aplikace, o které si uživatel u Luny řekl. */
class Otevirani(private val kde: Obrazovka) {
    /** Vrátí, proč to nejde, nebo nic. */
    fun proved(zprava: JSONObject): String? {
        val text = zprava.optString("text")
        return when (zprava.optString("co")) {
            "odkaz" -> odkaz(text)
            "aplikace" -> aplikace(text)
            "hudba" -> hudba(text, zprava.takeUnless { it.isNull("aplikace") }?.optString("aplikace"))
            "klavesa" -> klavesa(kde, text)
            "budik" -> budik(zprava, text)
            "casovac" -> casovac(zprava.optInt("sekund"))
            "budiky" -> spust(Intent(AlarmClock.ACTION_SHOW_ALARMS), kde.veta(R.string.bez_hodin))
            else -> kde.veta(R.string.umi_novejsi)
        }
    }

    private fun odkaz(adresa: String): String? {
        val kam = Uri.parse(adresa)
        // Jiné druhy odkazů umí v telefonu i volat nebo měnit nastavení.
        if (kam.scheme != "https" && kam.scheme != "http") return kde.veta(R.string.odkaz_neotevru)
        return spust(Intent(Intent.ACTION_VIEW, kam).addCategory(Intent.CATEGORY_BROWSABLE), kde.veta(R.string.odkaz_nema_co))
    }

    private fun najdi(jmeno: String): ResolveInfo? {
        val vsechny = kde.packageManager
            .queryIntentActivities(Intent(Intent.ACTION_MAIN).addCategory(Intent.CATEGORY_LAUNCHER), 0)
        return vyberAplikaci(jmeno, vsechny.map { it.loadLabel(kde.packageManager).toString() to it })
    }

    private fun aplikace(jmeno: String): String? {
        val balik = najdi(jmeno)?.activityInfo?.packageName
            ?: return NA_WEBU[jmeno]?.let { odkaz(it.first) } ?: kde.veta(R.string.aplikaci_nevidim, jmeno)
        val okno = kde.packageManager.getLaunchIntentForPackage(balik) ?: return kde.veta(R.string.nejde_otevrit, jmeno)
        return spust(okno, kde.veta(R.string.nejde_otevrit, jmeno))
    }

    private fun hudba(co: String, kym: String?): String? {
        val prehraj = Intent(MediaStore.INTENT_ACTION_MEDIA_PLAY_FROM_SEARCH)
            .putExtra(MediaStore.EXTRA_MEDIA_FOCUS, "vnd.android.cursor.item/*")
            .putExtra(SearchManager.QUERY, co)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        if (kym == null) {
            // Když přehrávačů umí hledat víc, nechá vybrat telefon.
            if (spust(prehraj, "") == null) return null
            return if (co.isEmpty()) kde.veta(R.string.bez_hudby) else hledejNaWebu("YouTube", co)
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
        val (uvod, hledani) = NA_WEBU[sluzba] ?: return kde.veta(R.string.aplikaci_nevidim, sluzba)
        return odkaz(if (co.isEmpty()) uvod else hledani + Uri.encode(co))
    }

    /** Budík si pak drží Hodiny v telefonu, zrušit jde jen v nich. */
    private fun budik(zprava: JSONObject, popis: String): String? {
        val hodina = zprava.optInt("hodina", -1)
        val minuta = zprava.optInt("minuta", -1)
        val dny = zprava.optJSONArray("dny").let { vse -> List(vse?.length() ?: 0) { vse!!.optInt(it) } }
        if (!platnyBudik(hodina, minuta, dny)) return kde.veta(R.string.spatny_cas)
        val budik = Intent(AlarmClock.ACTION_SET_ALARM)
            .putExtra(AlarmClock.EXTRA_HOUR, hodina)
            .putExtra(AlarmClock.EXTRA_MINUTES, minuta)
            .putExtra(AlarmClock.EXTRA_MESSAGE, popis)
            .putExtra(AlarmClock.EXTRA_SKIP_UI, true)
        if (dny.isNotEmpty()) budik.putIntegerArrayListExtra(AlarmClock.EXTRA_DAYS, ArrayList(dny))
        return spust(budik, kde.veta(R.string.bez_hodin))
    }

    private fun casovac(sekund: Int): String? {
        if (!platnyCasovac(sekund)) return kde.veta(R.string.spatny_cas)
        val casovac = Intent(AlarmClock.ACTION_SET_TIMER)
            .putExtra(AlarmClock.EXTRA_LENGTH, sekund)
            .putExtra(AlarmClock.EXTRA_SKIP_UI, true)
        return spust(casovac, kde.veta(R.string.bez_hodin))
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
