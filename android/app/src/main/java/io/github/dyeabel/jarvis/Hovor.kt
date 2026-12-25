package io.github.dyeabel.jarvis

/**
 * Rozhovor bez ťukání před každou větou. Rozhoduje, kdy po odpovědi zase poslouchat
 * a kdy už rozhovor skončil. Čas dostává po desetinách vteřiny.
 */
class Hovor {
    private var prepsano = false
    private var odezva = false
    private var ceka = 0
    private var klidu = 0
    private var prazdnych = 0

    /** Věta odešla k přepisu. Odezva od Luny může přijít dřív než přepis. */
    fun odeslano() {
        prepsano = false
        odezva = false
        ceka = 0
        klidu = 0
    }

    /** Vrátí `false`, když má rozhovor skončit. */
    fun prepsano(prazdne: Boolean, rozlouceni: Boolean): Boolean {
        prepsano = true
        prazdnych = if (prazdne) prazdnych + 1 else 0
        // Na hluk Luna neodpoví, není na co čekat.
        if (prazdne) odezva = true
        return !rozlouceni && prazdnych < 2
    }

    fun odezva() {
        odezva = true
    }

    /** Je čas zase poslouchat? Mikrofon by jinak slyšel i Lunu. */
    fun kus(pracuje: Boolean, mluvi: Boolean): Boolean {
        if (!prepsano) return false
        ceka++
        klidu = if (pracuje || mluvi) 0 else klidu + 1
        return klidu >= 6 && (odezva || ceka >= BEZ_ODEZVY)
    }

    private companion object {
        /** Některé povely Luna jen provede a nic k nim neřekne. */
        const val BEZ_ODEZVY = 50
    }
}
