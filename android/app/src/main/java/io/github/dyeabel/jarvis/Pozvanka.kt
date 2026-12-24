package io.github.dyeabel.jarvis

/** Obsah QR kódu z obrazovky počítače. */
data class Pozvanka(
    val adresa: String,
    val jmeno: String,
    val port: Int,
    /** SHA-256 certifikátu, podle kterého telefon Jarvise pozná. */
    val otisk: String,
    val kod: String,
) {
    companion object {
        private const val ZACATEK = "jarvis://sparovat?"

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
            )
            val plati = casti["v"] == "1" &&
                Regex("[0-9.]{7,15}").matches(pozvanka.adresa) &&
                Regex("[a-z0-9-]*").matches(pozvanka.jmeno) &&
                pozvanka.port in 1..65535 &&
                Regex("[0-9a-f]{64}").matches(pozvanka.otisk) &&
                Regex("[0-9a-f]{32}").matches(pozvanka.kod)
            return pozvanka.takeIf { plati }
        }
    }
}
