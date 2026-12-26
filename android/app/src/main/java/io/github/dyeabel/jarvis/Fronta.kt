package io.github.dyeabel.jarvis

import android.content.Context
import org.json.JSONObject
import java.io.File
import java.io.IOException

/** Jak dlouho zpráva odejde sama. Starší povel už platit nemusí, na ten se aplikace zeptá. */
private const val PLATI_MS = 10 * 60_000L

/** Víc zpráv čekat nemůže. */
private const val NEJVIC = 20

/** Zpráva, která čeká na spojení. [id] je čas, kdy vznikla. */
data class Cekajici(val id: Long, val cesta: String, val typ: String, val popis: String, val jista: Boolean = true) {
    /** Odejde sama? U té, kterou počítač možná už dostal, rozhodne uživatel. */
    fun sama(ted: Long) = jista && ted - id in 0..PLATI_MS
}

/** Zprávy, které se nepodařilo odeslat. Zůstanou v telefonu, i když se aplikace zavře. */
class Fronta(kde: Context) {
    private val slozka = File(kde.filesDir, "fronta")

    fun vse(): List<Cekajici> = synchronized(ZAMEK) {
        slozka.listFiles { soubor -> soubor.extension == "json" }.orEmpty().mapNotNull { soubor ->
            runCatching {
                val z = JSONObject(soubor.readText())
                Cekajici(
                    soubor.nameWithoutExtension.toLong(),
                    z.getString("cesta"),
                    z.getString("typ"),
                    z.getString("popis"),
                    z.getBoolean("jista"),
                )
            }.getOrNull()
        }.sortedBy { it.id }
    }

    /** Vrátí `false`, když už se další nevejde. Ne[jista] možná k počítači dorazila. */
    fun pridej(
        cesta: String,
        telo: ByteArray,
        typ: String,
        popis: String,
        jista: Boolean = true,
    ): Boolean = synchronized(ZAMEK) {
        val cekaji = vse()
        if (cekaji.size >= NEJVIC) return false
        val id = maxOf(System.currentTimeMillis(), (cekaji.lastOrNull()?.id ?: 0) + 1)
        runCatching {
            slozka.mkdirs()
            telo(id).writeBytes(telo)
            zapis(Cekajici(id, cesta, typ, popis, jista))
        }.onFailure { zahod(id) }.isSuccess
    }

    fun zahod(id: Long) = synchronized(ZAMEK) {
        zaznam(id).delete()
        telo(id).delete()
        Unit
    }

    fun smaz() = synchronized(ZAMEK) { slozka.deleteRecursively() }

    /** Odešle, co smí odejít samo, a k tomu zprávu, kterou uživatel [schvalil]. */
    fun odesli(pres: Spojeni, schvalil: Long? = null) = synchronized(POSILA) {
        for (zprava in vse()) {
            if (zprava.id != schvalil && !zprava.sama(System.currentTimeMillis())) continue
            try {
                pres.posli(zprava.cesta, telo(zprava.id).readBytes(), zprava.typ)
            } catch (e: Nedostupna) {
                throw e
            } catch (e: IOException) {
                // Podruhé by se povel mohl provést znovu, bez uživatele už ne.
                synchronized(ZAMEK) { if (zaznam(zprava.id).exists()) zapis(zprava.copy(jista = false)) }
                throw e
            }
            zahod(zprava.id)
        }
    }

    private fun zaznam(id: Long) = File(slozka, "$id.json")

    private fun telo(id: Long) = File(slozka, "$id.telo")

    private fun zapis(z: Cekajici) = zaznam(z.id).writeText(
        JSONObject().put("cesta", z.cesta).put("typ", z.typ).put("popis", z.popis).put("jista", z.jista).toString(),
    )

    private companion object {
        val ZAMEK = Any()

        /** Posílá jen jeden. Na síť se čeká dlouho, obrazovka mezitím frontu číst smí. */
        val POSILA = Any()
    }
}
