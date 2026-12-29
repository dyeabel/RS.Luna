package io.github.dyeabel.jarvis

import android.content.Context
import android.content.SharedPreferences
import android.os.Build
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLEncoder
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean
import javax.net.ssl.HostnameVerifier
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager
import kotlin.concurrent.thread

/** Luna požadavek odmítla. Důvod je z počítače, vlastní důvod telefonu nese [veta]. */
class Odmitnuto(val stav: Int, duvod: String, val veta: Veta? = null) : IOException(duvod)

/** Žádnou cestou se spojit nedalo, takže počítač určitě nic nedostal. */
class Nedostupna(proc: Throwable?) : IOException(proc?.message ?: "počítač není v síti", proc) // vnitřní: jen do logu

/** O kolik dřív smí začít lepší cesta, než se k ní přidá další. */
private const val NASKOK_MS = 250L

/** Spárovaný počítač. */
data class Pocitac(
    val adresa: String,
    val jmeno: String,
    val port: Int,
    val otisk: String,
    val klic: String,
    /** Adresa ve vlastní VPN. Prázdná, když se k počítači mimo domov nedá. */
    val venku: String = "",
    /** Jméno a port, na kterých je počítač vidět z internetu. Prázdné, když není. */
    val tunel: String = "",
) {
    /** Kudy k počítači mimo domov, pro člověka. */
    val cestyVenku get() = listOf(venku, tunel.substringBefore(':')).filter { it.isNotEmpty() }

    fun uloz(kam: SharedPreferences) = kam.edit()
        .putString("adresa", adresa)
        .putString("jmeno", jmeno)
        .putInt("port", port)
        .putString("otisk", otisk)
        .putString("klic", klic)
        .putString("venku", venku)
        .putString("tunel", tunel)
        .apply()

    companion object {
        fun zapomen(kde: SharedPreferences) = kde.edit().remove("klic").apply()

        fun nacti(odkud: SharedPreferences): Pocitac? {
            val klic = odkud.getString("klic", null) ?: return null
            return Pocitac(
                odkud.getString("adresa", null) ?: return null,
                odkud.getString("jmeno", null).orEmpty(),
                odkud.getInt("port", 0),
                odkud.getString("otisk", null) ?: return null,
                klic,
                odkud.getString("venku", null).orEmpty(),
                odkud.getString("tunel", null).orEmpty(),
            )
        }
    }
}

/**
 * Šifrované volání Luny. Všechno tu blokuje, volá se mimo hlavní vlákno. [jazyk] je `cs` nebo `en`,
 * počítač v něm vysvětlí odmítnutí a popíše plán.
 */
class Spojeni(
    private val pocitac: Pocitac,
    private val jazyk: () -> String,
    private val otviratTady: () -> Boolean = { false },
) {
    /** Adresa ve vlastní VPN, jak ji počítač řekl naposledy. */
    @Volatile
    var venku = pocitac.venku
        private set

    /** Jméno a port z internetu, jak je počítač řekl naposledy. */
    @Volatile
    var tunel = pocitac.tunel
        private set

    private data class Misto(val adresa: String, val port: Int)

    private val doma = Misto(pocitac.adresa, pocitac.port)

    /** Adresa z QR kódu, adresy mimo domov, a když ji router změnil, jméno počítače v síti. */
    private val mista get() = buildList {
        add(doma)
        if (venku.isNotEmpty()) add(Misto(venku, pocitac.port))
        if (tunel.isNotEmpty()) add(Misto(tunel.substringBefore(':'), tunel.substringAfter(':').toInt()))
        if (pocitac.jmeno.isNotEmpty()) {
            add(Misto("${pocitac.jmeno}.local", pocitac.port))
            add(Misto(pocitac.jmeno, pocitac.port))
        }
    }

    /** Kudy se jde k počítači jen z domácí sítě. Holé jméno by mohlo vést i přes VPN. */
    private val domaci = listOf(doma) +
        listOfNotNull(pocitac.jmeno.takeIf { it.isNotEmpty() }?.let { Misto("$it.local", pocitac.port) })

    @Volatile
    private var funguje = doma

    private val tls = SSLContext.getInstance("TLS").apply {
        init(null, arrayOf(JenLuna(pocitac.otisk)), null)
    }.socketFactory

    /** Místo jména se ověřuje přímo certifikát. */
    private val overeni = HostnameVerifier { _, spojeni ->
        val certifikat = spojeni.peerCertificates.firstOrNull() as? X509Certificate
        certifikat != null && otisk(certifikat) == pocitac.otisk
    }

    fun zavolej(
        cesta: String,
        telo: ByteArray? = null,
        typ: String = "application/json",
        cekat: Int = 60_000,
        jenDoma: Boolean = false,
        pozadi: Boolean = false,
    ): HttpURLConnection {
        val kudy = if (jenDoma) domaci else listOf(funguje) + (mista - funguje)
        val (misto, spojeni) = pripoj(kudy) {
            val spojeni = URL("https", it.adresa, it.port, cesta).openConnection() as HttpsURLConnection
            spojeni.apply {
                sslSocketFactory = tls
                hostnameVerifier = overeni
                connectTimeout = 4_000
                readTimeout = cekat
                useCaches = false
                if (pocitac.klic.isNotEmpty()) setRequestProperty("Authorization", "Bearer ${pocitac.klic}") // protokol
                setRequestProperty("X-Umi", "obrazky,budik")
                setRequestProperty("X-Jazyk", jazyk())
                if (pozadi) setRequestProperty("X-Pozadi", "ano")
                if (otviratTady()) setRequestProperty("X-Otevirat", "telefon")
                if (telo != null) {
                    requestMethod = "POST"
                    doOutput = true
                    setRequestProperty("Content-Type", typ)
                    setFixedLengthStreamingMode(telo.size)
                }
            }
        }
        if (!jenDoma) funguje = misto
        telo?.let { data -> spojeni.outputStream.use { it.write(data) } }
        val stav = spojeni.responseCode
        if (stav !in 200..299) {
            val duvod = spojeni.errorStream?.use { it.readBytes().decodeToString() }.orEmpty()
            spojeni.disconnect()
            throw runCatching { Odmitnuto(stav, JSONObject(duvod).getString("chyba")) }
                .getOrDefault(Odmitnuto(stav, "chyba $stav", Veta(R.string.chyba_cislo, listOf(stav))))
        }
        return spojeni
    }

    /**
     * Začne nejlepší cestou, a když se hned neozve, přidá k ní další. Kdo se spojí první, vyhrál.
     *
     * Tělo se tu ještě neposílá, jinak by se povel mohl provést dvakrát.
     */
    private fun pripoj(kudy: List<Misto>, otevri: (Misto) -> HttpsURLConnection): Pair<Misto, HttpsURLConnection> {
        val cekaji = ArrayDeque(kudy)
        val vysledky = LinkedBlockingQueue<Result<Pair<Misto, HttpsURLConnection>>>()
        val rozhodnuto = AtomicBoolean()
        var bezi = 0
        var chyba: Throwable? = null
        while (true) {
            val misto = cekaji.removeFirstOrNull()
            if (misto != null) {
                bezi++
                thread(name = "spojeni") {
                    val spojeni = otevri(misto)
                    val vysledek = runCatching { spojeni.connect() }.map { misto to spojeni }
                    val pozde = vysledek.isSuccess && !rozhodnuto.compareAndSet(false, true)
                    if (pozde || vysledek.isFailure) spojeni.disconnect()
                    if (!pozde) vysledky.add(vysledek)
                }
            } else if (bezi == 0) {
                throw Nedostupna(chyba)
            }
            val vysledek = if (cekaji.isEmpty()) vysledky.take() else vysledky.poll(NASKOK_MS, TimeUnit.MILLISECONDS)
            if (vysledek == null) continue
            bezi--
            vysledek.onSuccess { return it }.onFailure { chyba = it }
        }
    }

    /** Zvuk jedné věty a kolik vět má celá zpráva. */
    class Zvuk(val wav: ByteArray, val vet: Int)

    fun posli(cesta: String, telo: JSONObject): JSONObject =
        posli(cesta, telo.toString().toByteArray(), "application/json")

    fun posli(cesta: String, telo: ByteArray, typ: String): JSONObject {
        val odpoved = data(zavolej(cesta, telo, typ)).decodeToString()
        return if (odpoved.isBlank()) JSONObject() else JSONObject(odpoved)
    }

    /** Pošle něco, co starší Luna ještě neumí. */
    fun posliNove(cesta: String, telo: ByteArray, typ: String = "application/json"): JSONObject = try {
        posli(cesta, telo, typ)
    } catch (e: Odmitnuto) {
        throw if (e.stav == 404) stary() else e
    } catch (e: Nedostupna) {
        throw e
    } catch (e: IOException) {
        // Velké tělo starší Luna nedočte a spojení zavře dřív, než jde přečíst odpověď.
        val stav = runCatching { zavolej(cesta).disconnect() }.exceptionOrNull() as? Odmitnuto
        throw if (stav?.stav == 404) stary() else e
    }

    private fun stary() = Odmitnuto(404, "starší Luna", Veta(R.string.stary_pocitac)) // vnitřní: uživatel vidí větu vedle

    /** Namluvená [veta] zprávy. Starší Luna umí jen celou zprávu najednou. */
    fun zvuk(id: Long, veta: Int): Zvuk = try {
        val spojeni = zavolej("/zvuk/$id/$veta")
        Zvuk(data(spojeni), spojeni.getHeaderFieldInt("X-Casti", 1))
    } catch (e: Odmitnuto) {
        if (e.stav != 404 || veta > 0) throw e
        Zvuk(data(zavolej("/zvuk/$id")), 1)
    }

    /** Nakreslený obrázek. Luna si pamatuje jen několik posledních. */
    fun obrazek(cislo: Long): ByteArray = data(zavolej("/obrazek/$cislo"))

    /** Připomínky a časovače, které má telefon ohlásit sám. */
    fun plan() = JSONObject(data(zavolej("/plan", cekat = 10_000)).decodeToString())

    /** Je telefon v domácí síti s počítačem? */
    fun jeDoma() = try {
        zavolej("/plan", cekat = 10_000, jenDoma = true).disconnect()
        true
    } catch (_: Odmitnuto) {
        true
    } catch (_: IOException) {
        false
    }

    /** Ohlásí příchod domů a vrátí, co se má připomenout. */
    fun prichod(): List<String> {
        val odpoved = data(zavolej("/doma", "{}".toByteArray(), jenDoma = true)).decodeToString()
        val pripominky = JSONObject(odpoved).getJSONArray("pripominky")
        return List(pripominky.length()) { pripominky.getString(it) }
    }

    /** Úkoly, návyky, projekty a čas. */
    fun ukoly(): JSONObject = nove("/ukoly")

    /** Dřívější rozhovory, ve kterých zaznělo [hledej]. */
    fun historie(hledej: String): JSONObject = nove("/historie?hledej=${URLEncoder.encode(hledej, "UTF-8")}")

    /** Jeden rozhovor, nejdál po událost [po]. */
    fun rozhovor(ktery: Long, po: Long? = null): JSONObject =
        nove("/historie/$ktery" + if (po == null) "" else "?do=$po")

    /** Nová konverzace, navázání nebo smazání. */
    fun historie(zmena: JSONObject): JSONObject = posliNove("/historie", zmena.toString().toByteArray())

    private fun nove(cesta: String) = try {
        JSONObject(data(zavolej(cesta)).decodeToString())
    } catch (e: Odmitnuto) {
        throw if (e.stav == 404) stary() else e
    }

    private fun data(spojeni: HttpURLConnection) = spojeni.inputStream.use { it.readBytes() }

    /**
     * Čte zprávy, dokud se spojení nepřeruší. Luna se ozve aspoň každých 15 sekund. Z [pozadi]
     * telefon nic otevřít nesmí, počítač to musí vědět.
     */
    fun zpravy(od: Long, pozadi: Boolean, pripojeno: (HttpURLConnection) -> Unit, zprava: (JSONObject) -> Unit) {
        // Po návratu domů se jde zase přímo, ne oklikou přes internet.
        funguje = doma
        val spojeni = zavolej("/zpravy?od=$od", cekat = 40_000, pozadi = pozadi)
        // Starší Luna hlavičku neposílá, pak zůstane, co telefon ví.
        spojeni.getHeaderField("X-Venku")?.takeIf(Pozvanka::jeVenku)?.let { venku = it }
        spojeni.getHeaderField("X-Tunel")?.takeIf(Pozvanka::jeTunel)?.let { tunel = it }
        pripojeno(spojeni)
        try {
            spojeni.inputStream.bufferedReader().useLines { radky ->
                radky.filter { it.startsWith("data:") }
                    .forEach { zprava(JSONObject(it.removePrefix("data:"))) }
            }
        } finally {
            spojeni.disconnect()
        }
    }

    companion object {
        fun sparuj(pozvanka: Pozvanka, jazyk: () -> String): Pocitac {
            val nesparovany =
                Pocitac(pozvanka.adresa, pozvanka.jmeno, pozvanka.port, pozvanka.otisk, "", pozvanka.venku)
            val zadost = JSONObject().put("kod", pozvanka.kod).put("jmeno", Build.MODEL)
            val klic = Spojeni(nesparovany, jazyk).posli("/sparovat", zadost).getString("klic")
            // Přes internet Luna nikoho nespáruje, tak se to tudy ani nezkouší.
            return nesparovany.copy(klic = klic, tunel = pozvanka.tunel)
        }
    }
}

/** Proč se nepodařilo, na co se telefon ptal. */
fun Context.proc(chyba: Throwable): String = when (chyba) {
    is Odmitnuto -> chyba.veta?.let(::slozVetu) ?: chyba.message.orEmpty().replaceFirstChar(Char::uppercase)
    is IOException -> slozVetu(Veta(R.string.pocitac_nedostupny))
    else -> slozVetu(Veta(R.string.nerozumim))
}

private fun otisk(certifikat: X509Certificate): String =
    MessageDigest.getInstance("SHA-256").digest(certifikat.encoded)
        .joinToString("") { "%02x".format(it) }

/** Věří jedinému certifikátu, tomu z QR kódu. Žádné autority nepotřebuje. */
@Suppress("CustomX509TrustManager")
private class JenLuna(private val otisk: String) : X509TrustManager {
    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        if (chain.isEmpty() || otisk(chain[0]) != otisk) {
            throw CertificateException("tohle není spárovaná Luna") // vnitřní: jen do logu
        }
    }

    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) =
        throw CertificateException("telefon žádná spojení nepřijímá") // vnitřní: jen do logu

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
}
