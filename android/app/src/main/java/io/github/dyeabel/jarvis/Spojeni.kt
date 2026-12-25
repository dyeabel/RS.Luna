package io.github.dyeabel.jarvis

import android.content.SharedPreferences
import android.os.Build
import org.json.JSONObject
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL
import java.security.MessageDigest
import java.security.cert.CertificateException
import java.security.cert.X509Certificate
import javax.net.ssl.HostnameVerifier
import javax.net.ssl.HttpsURLConnection
import javax.net.ssl.SSLContext
import javax.net.ssl.X509TrustManager

/** Luna požadavek odmítla. */
class Odmitnuto(val stav: Int, duvod: String) : IOException(duvod)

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

/** Šifrované volání Luny. Všechno tu blokuje, volá se mimo hlavní vlákno. */
class Spojeni(private val pocitac: Pocitac, private val otviratTady: () -> Boolean = { false }) {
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
    ): HttpURLConnection {
        var chyba: IOException? = null
        // Doma se počítač ozve hned. Když ne, nemá smysl zdržovat cestu, která vede odjinud.
        val dalsiCesta = venku.isNotEmpty() || tunel.isNotEmpty()
        for (misto in listOf(funguje) + (mista - funguje)) {
            val spojeni = URL("https", misto.adresa, misto.port, cesta).openConnection() as HttpsURLConnection
            try {
                spojeni.sslSocketFactory = tls
                spojeni.hostnameVerifier = overeni
                spojeni.connectTimeout = if (misto == doma && dalsiCesta) 1_500 else 4_000
                spojeni.readTimeout = cekat
                spojeni.useCaches = false
                if (pocitac.klic.isNotEmpty()) {
                    spojeni.setRequestProperty("Authorization", "Bearer ${pocitac.klic}")
                }
                if (otviratTady()) spojeni.setRequestProperty("X-Otevirat", "telefon")
                if (telo != null) {
                    spojeni.requestMethod = "POST"
                    spojeni.doOutput = true
                    spojeni.setRequestProperty("Content-Type", typ)
                    spojeni.setFixedLengthStreamingMode(telo.size)
                }
                // Dokud se nepošle tělo, smí se zkusit další adresa. Potom by se povel
                // mohl provést dvakrát.
                spojeni.connect()
            } catch (e: IOException) {
                spojeni.disconnect()
                chyba = e
                continue
            }
            funguje = misto
            telo?.let { data -> spojeni.outputStream.use { it.write(data) } }
            val stav = spojeni.responseCode
            if (stav !in 200..299) {
                val duvod = spojeni.errorStream?.use { it.readBytes().decodeToString() }.orEmpty()
                spojeni.disconnect()
                throw Odmitnuto(stav, runCatching { JSONObject(duvod).getString("chyba") }.getOrDefault("chyba $stav"))
            }
            return spojeni
        }
        throw chyba ?: IOException("počítač není v síti")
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
    } catch (e: IOException) {
        // Velké tělo starší Luna nedočte a spojení zavře dřív, než jde přečíst odpověď.
        val stav = runCatching { zavolej(cesta).disconnect() }.exceptionOrNull() as? Odmitnuto
        throw if (stav?.stav == 404) stary() else e
    }

    private fun stary() = Odmitnuto(404, "Na tohle potřebuje počítač novější verzi Luny")

    /** Namluvená [veta] zprávy. Starší Luna umí jen celou zprávu najednou. */
    fun zvuk(id: Long, veta: Int): Zvuk = try {
        val spojeni = zavolej("/zvuk/$id/$veta")
        Zvuk(data(spojeni), spojeni.getHeaderFieldInt("X-Casti", 1))
    } catch (e: Odmitnuto) {
        if (e.stav != 404 || veta > 0) throw e
        Zvuk(data(zavolej("/zvuk/$id")), 1)
    }

    /** Připomínky a časovače, které má telefon ohlásit sám. */
    fun plan() = JSONObject(data(zavolej("/plan", cekat = 10_000)).decodeToString())

    /** Úkoly, návyky, projekty a čas. */
    fun ukoly(): JSONObject = try {
        JSONObject(data(zavolej("/ukoly")).decodeToString())
    } catch (e: Odmitnuto) {
        throw if (e.stav == 404) stary() else e
    }

    private fun data(spojeni: HttpURLConnection) = spojeni.inputStream.use { it.readBytes() }

    /** Čte zprávy, dokud se spojení nepřeruší. Luna se ozve aspoň každých 15 sekund. */
    fun zpravy(od: Long, pripojeno: (HttpURLConnection) -> Unit, zprava: (JSONObject) -> Unit) {
        // Po návratu domů se jde zase přímo, ne oklikou přes internet.
        funguje = doma
        val spojeni = zavolej("/zpravy?od=$od", cekat = 40_000)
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
        fun sparuj(pozvanka: Pozvanka): Pocitac {
            val nesparovany =
                Pocitac(pozvanka.adresa, pozvanka.jmeno, pozvanka.port, pozvanka.otisk, "", pozvanka.venku)
            val zadost = JSONObject().put("kod", pozvanka.kod).put("jmeno", Build.MODEL)
            val klic = Spojeni(nesparovany).posli("/sparovat", zadost).getString("klic")
            // Přes internet Luna nikoho nespáruje, tak se to tudy ani nezkouší.
            return nesparovany.copy(klic = klic, tunel = pozvanka.tunel)
        }
    }
}

private fun otisk(certifikat: X509Certificate): String =
    MessageDigest.getInstance("SHA-256").digest(certifikat.encoded)
        .joinToString("") { "%02x".format(it) }

/** Věří jedinému certifikátu, tomu z QR kódu. Žádné autority nepotřebuje. */
@Suppress("CustomX509TrustManager")
private class JenLuna(private val otisk: String) : X509TrustManager {
    override fun checkServerTrusted(chain: Array<X509Certificate>, authType: String) {
        if (chain.isEmpty() || otisk(chain[0]) != otisk) {
            throw CertificateException("tohle není spárovaná Luna")
        }
    }

    override fun checkClientTrusted(chain: Array<X509Certificate>, authType: String) =
        throw CertificateException("telefon žádná spojení nepřijímá")

    override fun getAcceptedIssuers(): Array<X509Certificate> = emptyArray()
}
