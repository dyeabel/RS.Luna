package io.github.dyeabel.jarvis

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

class JazykTest {
    @Test
    fun telefonUrciJazyk() {
        for (cesky in listOf("cs", "sk")) assertTrue(cesky, jeCesky(Jazyk.TELEFON, cesky))
        for (jiny in listOf("en", "de", "")) assertFalse(jiny, jeCesky(Jazyk.TELEFON, jiny))
        for (telefon in listOf("cs", "en", "de")) {
            assertTrue(telefon, jeCesky(Jazyk.CS, telefon))
            assertFalse(telefon, jeCesky(Jazyk.EN, telefon))
        }
    }

    @Test
    fun textyMajiObePodoby() {
        val anglicky = texty("values")
        val cesky = texty("values-cs")
        assertTrue(anglicky.isNotEmpty())
        assertEquals(anglicky.keys, cesky.keys)
        for ((jmeno, text) in anglicky) {
            val preklad = cesky.getValue(jmeno)
            assertEquals(jmeno, tvary(text, "one", "other"), text.keys)
            assertEquals(jmeno, tvary(text, "one", "few", "other"), preklad.keys)
            val znacky = znacky(text.getValue(text.keys.last()))
            for (tvar in text.values + preklad.values) {
                assertTrue(jmeno, tvar.isNotBlank())
                assertEquals(jmeno, znacky, znacky(tvar))
            }
            for (tvar in text.values) assertFalse("$jmeno: $tvar", tvar.any { it.lowercaseChar() in "áčďéěíňóřšťúůýž" })
        }
    }

    /** Prostý text má jediný tvar bez jména, množné číslo [ocekavane]. */
    private fun tvary(text: Map<String, String>, vararg ocekavane: String) = if ("" in text) setOf("") else ocekavane.toSet()

    private fun znacky(text: String) = Regex("%[^%\\s]*?[a-z]").findAll(text).map { it.value }.sorted().toList()

    /** Všechny texty ze složky podle jména, každý s tvary množného čísla. */
    private fun texty(slozka: String): Map<String, Map<String, String>> {
        val soubor = DocumentBuilderFactory.newInstance().newDocumentBuilder().parse(File("src/main/res/$slozka/texty.xml"))
        return prvky(soubor.documentElement).associate { prvek ->
            prvek.getAttribute("name") to when (prvek.tagName) {
                "plurals" -> prvky(prvek).associate { it.getAttribute("quantity") to it.textContent }
                else -> mapOf("" to prvek.textContent)
            }
        }
    }

    private fun prvky(v: Element) = (0 until v.childNodes.length).map(v.childNodes::item).filterIsInstance<Element>()
}
