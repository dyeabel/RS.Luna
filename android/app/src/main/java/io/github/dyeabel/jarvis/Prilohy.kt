package io.github.dyeabel.jarvis

import android.content.ContentResolver
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.provider.OpenableColumns
import android.util.Base64
import org.json.JSONArray
import org.json.JSONObject
import java.io.ByteArrayOutputStream
import java.io.IOException
import java.io.InputStream

/** Delší strana fotky pro model. Větší by si zmenšil sám. */
private const val NEJDELSI = 1568
private const val NAHLED = 320
const val NEJVIC_FOTEK = 4
const val NEJVIC_SOUBORU = 4

/** Kolik smí mít soubory dohromady, víc Jarvis nepřijme. */
const val NEJVETSI_SOUBORY = 20 * 1024 * 1024

/** Kolik znaků textu Jarvis přijme. */
const val NEJDELSI_TEXT = 100_000

/** Co uživatel přidal k další větě. */
sealed interface Priloha {
    class Fotka(val jpeg: ByteArray, val nahled: Bitmap) : Priloha

    class Soubor(val jmeno: String, val data: ByteArray) : Priloha

    class Text(val text: String) : Priloha {
        val odkaz = jeOdkaz(text)
        val popis = if (odkaz) text.substringAfter("://").removePrefix("www.").substringBefore('/') else {
            text.lineSequence().first().take(40)
        }
    }
}

fun jeOdkaz(text: String) = Regex("https?://[^\\s/]+\\S*").matches(text.trim())

/** Zmenší fotku a otočí ji podle značky v souboru. Poloha a ostatní údaje se tím zahodí. */
fun nactiFotku(odkud: ContentResolver, kde: Uri): Priloha.Fotka {
    // Jiná aplikace nesmí podstrčit soubor, ke kterému má přístup jen Jarvis.
    if (kde.scheme != "content") throw IOException("tohle není fotka")
    val fotka = ImageDecoder.decodeBitmap(ImageDecoder.createSource(odkud, kde)) { dekoder, o, _ ->
        val (sirka, vyska) = zmensi(o.size.width, o.size.height, NEJDELSI)
        dekoder.setTargetSize(sirka, vyska)
        dekoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
    }
    val jpeg = ByteArrayOutputStream().also { fotka.compress(Bitmap.CompressFormat.JPEG, 85, it) }.toByteArray()
    val (sirka, vyska) = zmensi(fotka.width, fotka.height, NAHLED)
    return Priloha.Fotka(jpeg, Bitmap.createScaledBitmap(fotka, sirka, vyska, true))
}

/** Přečte soubor, dokud nepřekročí [nejvic] bajtů. */
fun nactiSoubor(odkud: ContentResolver, kde: Uri, nejvic: Int): Priloha.Soubor {
    if (kde.scheme != "content") throw IOException("tohle není soubor")
    val jmeno = odkud.query(kde, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    }
    val data = odkud.openInputStream(kde)?.use { nejvys(it, nejvic + 1) } ?: throw IOException("soubor nejde otevřít")
    if (data.size > nejvic) throw PrilisVelky()
    return Priloha.Soubor(jmeno ?: kde.lastPathSegment ?: "soubor", data)
}

/** readNBytes je až od Androidu 13. */
private fun nejvys(proud: InputStream, kolik: Int): ByteArray {
    val data = ByteArrayOutputStream()
    val kus = ByteArray(64 * 1024)
    while (data.size() < kolik) {
        val precteno = proud.read(kus, 0, minOf(kus.size, kolik - data.size()))
        if (precteno < 0) break
        data.write(kus, 0, precteno)
    }
    return data.toByteArray()
}

class PrilisVelky : IOException("soubor je moc velký")

fun velikost(bajtu: Int) = when {
    bajtu < 1024 * 1024 -> "${(bajtu + 1023) / 1024} kB"
    else -> "${bajtu / (1024 * 1024)},${bajtu % (1024 * 1024) * 10 / (1024 * 1024)} MB"
}

/** Umí z něj Jarvis něco vyčíst? Ostatní jde jen uložit do počítače. */
fun jdeCist(jmeno: String) = jmeno.substringAfterLast('.', "").lowercase() in setOf(
    "pdf", "docx", "xlsx", "xlsm", "xls", "ods", "pptx", "odt", "odp", "txt", "md", "csv", "json", "xml", "html", "htm", "log",
)

fun zmensi(sirka: Int, vyska: Int, nejvic: Int): Pair<Int, Int> {
    val delsi = maxOf(sirka, vyska)
    if (delsi <= nejvic) return sirka to vyska
    val mensi = { kolik: Int -> (kolik.toLong() * nejvic / delsi).toInt().coerceAtLeast(1) }
    return mensi(sirka) to mensi(vyska)
}

/** Tělo zprávy. Skládá se rovnou z bajtů, velký soubor by se jako text do paměti telefonu nevešel třikrát. */
fun zprava(text: String, prilohy: List<Priloha>): ByteArray {
    val fotky = JSONArray()
    prilohy.filterIsInstance<Priloha.Fotka>().forEach { fotky.put(Base64.encodeToString(it.jpeg, Base64.NO_WRAP)) }
    val zaklad = JSONObject()
        .put("text", text)
        .put("fotky", fotky)
        .put("vlozeno", prilohy.filterIsInstance<Priloha.Text>().joinToString("\n") { it.text })
        .toString()
    val soubory = prilohy.filterIsInstance<Priloha.Soubor>()
    val telo = ByteArrayOutputStream(zaklad.length + soubory.sumOf { it.data.size / 3 * 4 + 1000 })
    telo.write(zaklad.dropLast(1).toByteArray())
    telo.write(",\"soubory\":[".toByteArray())
    soubory.forEachIndexed { i, soubor ->
        val zacatek = "${if (i > 0) "," else ""}{\"jmeno\":${JSONObject.quote(soubor.jmeno)},\"data\":\""
        telo.write(zacatek.toByteArray())
        telo.write(Base64.encode(soubor.data, Base64.NO_WRAP))
        telo.write("\"}".toByteArray())
    }
    telo.write("]}".toByteArray())
    return telo.toByteArray()
}

/** Co se dá s přílohou udělat jedním ťuknutím. */
fun napady(prilohy: List<Priloha>): List<String> {
    val text = prilohy.filterIsInstance<Priloha.Text>().firstOrNull()
    val soubory = prilohy.filterIsInstance<Priloha.Soubor>()
    return when {
        soubory.any { !jdeCist(it.jmeno) } -> listOf("Ulož to do počítače", "Otevři to na počítači")
        soubory.isNotEmpty() -> listOf("Shrň to", "Přelož to do češtiny", "Ulož to do počítače", "Otevři to na počítači")
        prilohy.any { it is Priloha.Fotka } -> listOf("Co je na fotce?", "Přečti, co je tam napsané", "Přelož to do češtiny", "Ulož to do počítače")
        text == null -> emptyList()
        text.odkaz -> listOf("Shrň to", "Otevři to na počítači", "Dej to do schránky počítače")
        else -> listOf("Shrň to", "Přelož to do češtiny", "Dej to do schránky počítače", "Ulož to do poznámek")
    }
}
