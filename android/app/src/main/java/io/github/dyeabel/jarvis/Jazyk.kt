package io.github.dyeabel.jarvis

import android.content.Context
import android.content.res.Configuration
import android.content.res.Resources
import java.util.Locale

/** Jazyk aplikace. Luna odpovídá v řeči věty, na tomhle to nezávisí. */
enum class Jazyk { TELEFON, CS, EN }

/** Text z `texty.xml` a co do něj doplnit. Složí se, až když je po ruce [Context]. */
data class Veta(val id: Int, val udaje: List<Any> = emptyList())

/** Slovákovi je bližší čeština, komukoli jinému angličtina. */
fun jeCesky(volba: Jazyk, telefon: String): Boolean = when (volba) {
    Jazyk.TELEFON -> telefon == "cs" || telefon == "sk"
    Jazyk.CS -> true
    Jazyk.EN -> false
}

/** Jazyk, ve kterém aplikace právě je, `cs` nebo `en`. */
fun Context.rec(): String {
    val telefon = Resources.getSystem().configuration.locales[0].language
    return if (jeCesky(Volby(this).jazyk, telefon)) "cs" else "en"
}

/** Mění jen jazyk. Nulová velikost písma znamená tu, která je nastavená v telefonu. */
fun Context.podobaJazyka() = Configuration().apply {
    setLocale(Locale.forLanguageTag(rec()))
    fontScale = 0f
}

fun Context.vJazyce(): Context = createConfigurationContext(podobaJazyka())

fun Context.slozVetu(veta: Veta): String = vJazyce().getString(veta.id, *veta.udaje.toTypedArray())
