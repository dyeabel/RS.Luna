package io.github.dyeabel.jarvis

import android.content.Context
import android.content.SharedPreferences

/** Nastavení aplikace. Zůstává jen v tomto telefonu. */
class Volby(kde: Context) {
    val pamet: SharedPreferences = kde.getSharedPreferences("jarvis", Context.MODE_PRIVATE)

    var nahlas: Boolean
        get() = pamet.getBoolean("nahlas", true)
        set(v) = pamet.edit().putBoolean("nahlas", v).apply()

    /** Ťuknutí na mikrofon začne rozhovor, který pokračuje sám. */
    var hovor: Boolean
        get() = pamet.getBoolean("hovor", true)
        set(v) = pamet.edit().putBoolean("hovor", v).apply()

    /** Kolikrát rychleji než u počítače Luna v telefonu mluví. */
    var rychlost: Float
        get() = pamet.getFloat("rychlost", 1f)
        set(v) = pamet.edit().putFloat("rychlost", v).apply()

    var vibrace: Boolean
        get() = pamet.getBoolean("vibrace", true)
        set(v) = pamet.edit().putBoolean("vibrace", v).apply()

    var nezhasinat: Boolean
        get() = pamet.getBoolean("nezhasinat", false)
        set(v) = pamet.edit().putBoolean("nezhasinat", v).apply()

    /** Otevírat odkazy a hudbu v telefonu, i když uživatel místo neřekne. */
    var otviratTady: Boolean
        get() = pamet.getBoolean("otviratTady", false)
        set(v) = pamet.edit().putBoolean("otviratTady", v).apply()

    /** Držet spojení s Lunou, i když aplikace není vidět. Stojí to baterii, zapíná to uživatel. */
    var pozadi: Boolean
        get() = pamet.getBoolean("pozadi", false)
        set(v) = pamet.edit().putBoolean("pozadi", v).apply()

    /** Číslo poslední zprávy, kterou telefon dostal, ať ji ukázalo okno, nebo oznámení. */
    var videno: Long
        get() = pamet.getLong("videno", 0)
        set(v) = pamet.edit().putLong("videno", v).apply()

    var motiv: Motiv
        get() = vyber(pamet.getString("motiv", null), Motiv.TMAVY)
        set(v) = pamet.edit().putString("motiv", v.name).apply()

    var odstin: Odstin
        get() = vyber(pamet.getString("odstin", null), Odstin.MODRA)
        set(v) = pamet.edit().putString("odstin", v.name).apply()

    var jazyk: Jazyk
        get() = vyber(pamet.getString("jazyk", null), Jazyk.TELEFON)
        set(v) = pamet.edit().putString("jazyk", v.name).apply()

    /** Násobek běžné velikosti písma v rozhovoru. */
    var pismo: Float
        get() = pamet.getFloat("pismo", 1f)
        set(v) = pamet.edit().putFloat("pismo", v).apply()

    /** Číslo poslední zprávy, kterou uživatel z rozhovoru smazal. */
    var smazanoDo: Long
        get() = pamet.getLong("smazanoDo", 0)
        set(v) = pamet.edit().putLong("smazanoDo", v).apply()

    /** Ohlašovat připomínky a časovače i se zavřenou aplikací. */
    var upozornovat: Boolean
        get() = pamet.getBoolean("upozornovat", true)
        set(v) = pamet.edit().putBoolean("upozornovat", v).apply()

    /** O povolení oznámení si aplikace sama řekne jen jednou. */
    var zeptanoUpozorneni: Boolean
        get() = pamet.getBoolean("zeptanoUpozorneni", false)
        set(v) = pamet.edit().putBoolean("zeptanoUpozorneni", v).apply()

    /** Co a kdy ohlásit, spravuje [Upozorneni]. */
    var plan: String
        get() = pamet.getString("plan", null) ?: "[]"
        set(v) = pamet.edit().putString("plan", v).apply()

    var hotovoDo: Long
        get() = pamet.getLong("hotovoDo", 0)
        set(v) = pamet.edit().putLong("hotovoDo", v).apply()

    /** Co a kdy telefon ohlásil sám, zápis jako [plan]. */
    var ohlasene: String
        get() = pamet.getString("ohlasene", null) ?: "[]"
        set(v) = pamet.edit().putString("ohlasene", v).apply()

    /** Čeká nějaká připomínka na příchod domů? */
    var cekaDoma: Boolean
        get() = pamet.getBoolean("cekaDoma", false)
        set(v) = pamet.edit().putBoolean("cekaDoma", v).apply()

    /** Odkdy je telefon mimo domov. Nula, když je doma nebo to neví. */
    var prycOd: Long
        get() = pamet.getLong("prycOd", 0)
        set(v) = pamet.edit().putLong("prycOd", v).apply()

    /** Všechno, co mění vzhled. Když se liší, je potřeba obrazovku překreslit. */
    val podoba get() = listOf(motiv, odstin, pismo)
}

/** Neznámou hodnotu, třeba z jiné verze aplikace, nahradí výchozí. */
private inline fun <reified T : Enum<T>> vyber(jmeno: String?, vychozi: T): T =
    enumValues<T>().find { it.name == jmeno } ?: vychozi
