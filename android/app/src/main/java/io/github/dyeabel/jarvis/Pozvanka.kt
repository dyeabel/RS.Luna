package io.github.dyeabel.jarvis

/** Obsah QR kódu z obrazovky počítače. */
data class Pozvanka(
    val adresa: String,
    val jmeno: String,
    val port: Int,
    /** SHA-256 certifikátu, podle kterého telefon Luny pozná. */
    val otisk: String,
    val kod: String,
    /** Adresa ve vlastní VPN, když ji má počítač zapnutou. */
    val venku: String = "",
) {
    companion object {
        private const val ZACATEK = "jarvis://sparovat?"
        private val ADRESA = Regex("[0-9.]{7,15}")

        /** Adresa mimo domov, prázdná je v pořádku. */
        fun jeVenku(adresa: String) = adresa.isEmpty() || ADRESA.matches(adresa)

        fun precti(text: String): Pozvanka? {
            if (!text.startsWith(ZACATEK)) return null
            val casti = text.removePrefix(ZACATEK).split('&').associate {
                it.substringBefore('=') to it.substringAfter('=', "")
            }
            val pozvanka = Pozvanka(
                adresa = casti["a"].orEmpty(),
                jmeno = casti["n"].orEmpty(),
                port = casti["p"]?.toIntOrNull() ?: 0,
                otisk = casti["o"].orEmpty(),
                kod = casti["k"].orEmpty(),
                venku = casti["m"].orEmpty(),
            )
            val plati = casti["v"] == "1" &&
                ADRESA.matches(pozvanka.adresa) &&
                jeVenku(pozvanka.venku) &&
                Regex("[a-z0-9-]*").matches(pozvanka.jmeno) &&
                pozvanka.port in 1..65535 &&
                Regex("[0-9a-f]{64}").matches(pozvanka.otisk) &&
                Regex("[0-9a-f]{32}").matches(pozvanka.kod)
            return pozvanka.takeIf { plati }
        }
    }
}
