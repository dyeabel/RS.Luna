package io.github.dyeabel.jarvis

import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.util.Locale
import org.json.JSONObject

/** Jak se nová událost opakuje. */
enum class Opakovani(val jmeno: Int, val klic: String?) {
    NE(R.string.neopakuje_se, null),
    DENNE(R.string.kazdy_den, "denne"),
    TYDNE(R.string.kazdy_tyden, "tydne"),
    MESICNE(R.string.kazdy_mesic, "mesicne"),
    ROCNE(R.string.kazdy_rok, "rocne"),
}

/** Rozepsaná událost. Časy jsou podle hodin počítače, telefon je nepřepočítává. */
data class Udalost(
    val uid: String?,
    /** Začátek, který měl uživatel před sebou. Podle něj počítač pozná, že se mezitím nezměnila. */
    val bylo: Long?,
    val nazev: String,
    val misto: String,
    val od: LocalDateTime,
    val konec: LocalDateTime,
    val celyDen: Boolean,
    val opakujeSe: Boolean,
    val opakovani: Opakovani = Opakovani.NE,
) {
    /** Poslední den události. Celodenní končí až o půlnoci, takže o den dřív. */
    val posledniDen: LocalDate get() = if (celyDen) konec.toLocalDate().minusDays(1) else konec.toLocalDate()

    /** Posune celou událost, délka zůstane. */
    fun sDnem(den: LocalDate): Udalost {
        val novy = den.atTime(od.toLocalTime())
        return copy(od = novy, konec = konec.plusSeconds(novy.sekundy() - od.sekundy()))
    }

    fun sPoslednimDnem(den: LocalDate) = copy(konec = maxOf(den, od.toLocalDate()).plusDays(1).atStartOfDay())

    fun sZacatkem(cas: LocalTime): Udalost {
        val novy = od.toLocalDate().atTime(cas)
        return copy(od = novy, konec = konec.plusSeconds(novy.sekundy() - od.sekundy()))
    }

    /** Konec dřív než začátek znamená druhý den ráno. */
    fun sKoncem(cas: LocalTime): Udalost {
        val dnes = od.toLocalDate().atTime(cas)
        return copy(konec = if (dnes > od) dnes else dnes.plusDays(1))
    }

    fun sCelymDnem(cely: Boolean) = when {
        cely == celyDen -> this
        cely -> copy(celyDen = true, od = od.toLocalDate().atStartOfDay(), konec = konec.minusSeconds(1).toLocalDate().plusDays(1).atStartOfDay())
        else -> od.toLocalDate().atTime(9, 0).let { copy(celyDen = false, od = it, konec = it.plusHours(1)) }
    }

    fun zmena(): JSONObject = JSONObject().put(
        "udalost",
        JSONObject()
            .put("uid", uid ?: JSONObject.NULL)
            .put("bylo", bylo ?: JSONObject.NULL)
            .put("nazev", nazev.trim())
            .put("misto", misto.trim())
            .put("zacatek", od.sekundy())
            .put("konec", konec.sekundy())
            .put("cely_den", celyDen)
            .put("opakovat", opakovani.klic ?: JSONObject.NULL),
    )

    fun zruseni(vse: Boolean): JSONObject =
        JSONObject().put("zrus", JSONObject().put("uid", uid).put("bylo", bylo).put("vse", vse))

    companion object {
        /** `null` u události, kterou Luna měnit neumí. */
        fun nacti(z: JSONObject): Udalost? {
            if (!z.has("uid")) return null
            val od = z.getLong("zacatek")
            return Udalost(
                uid = z.getString("uid"),
                bylo = od,
                nazev = z.optString("nazev"),
                misto = z.optString("misto"),
                od = cas(od),
                konec = cas(z.getLong("konec")),
                celyDen = z.optBoolean("cely_den"),
                opakujeSe = z.optBoolean("opakuje"),
            )
        }

        /** Nová na nejbližší celou hodinu, večer na zítra ráno. */
        fun nova(ted: LocalDateTime): Udalost {
            val hodina = ted.toLocalDate().atTime(ted.hour, 0).plusHours(1)
            val od = if (hodina.hour in 7..20) hodina else hodina.plusHours(4).toLocalDate().atTime(9, 0)
            return Udalost(null, null, "", "", od, od.plusHours(1), celyDen = false, opakujeSe = false)
        }

        private fun cas(sekundy: Long) = LocalDateTime.ofInstant(Instant.ofEpochSecond(sekundy), ZoneOffset.UTC)
    }
}

private fun LocalDateTime.sekundy() = toEpochSecond(ZoneOffset.UTC)

private val HODINA = DateTimeFormatter.ofPattern("H:mm")

fun LocalDate.slovy(jazyk: Locale): String =
    format(DateTimeFormatter.ofPattern(if (jazyk.language == "cs") "EEEE d. M. yyyy" else "EEEE, d MMMM yyyy", jazyk)) // vnitřní: vzor dne

fun LocalTime.slovy(): String = format(HODINA)
