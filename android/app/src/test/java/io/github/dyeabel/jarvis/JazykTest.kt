package io.github.dyeabel.jarvis

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.w3c.dom.Element
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory

private const val CESKA = "áčďéěíňóřšťúůýž"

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
            for (tvar in text.values) assertFalse("$jmeno: $tvar", tvar.any { it.lowercaseChar() in CESKA })
        }
    }

    /** Text patří do `texty.xml`, jinak ho uživatel v jednom z jazyků nepřečte. */
    @Test
    fun zadnyTextNezustalVKodu() {
        val soubory = File("src/main/java").walkTopDown().filter { it.extension == "kt" }.toList()
        assertTrue(soubory.size > 20)
        val vKodu = soubory.flatMap { soubor -> soubor.readLines().filter(::jeText).map { "${soubor.name}: ${it.trim()}" } }
        val natvrdo = Regex("android:(text|contentDescription|hint)=\"(?!@)[^\"]+\"")
        val vRozlozeni = File("src/main/res/layout").listFiles().orEmpty()
            .flatMap { soubor -> natvrdo.findAll(soubor.readText()).map { "${soubor.name}: ${it.value}" } }
        assertEquals("", (vKodu + vRozlozeni).joinToString("\n"))
    }

    @Test
    fun textVKoduSePozna() {
        listOf("""hint = "Hledat"+"Nová" """, """ukaz("Pick a photo")""", """rekni("příloh: ${'$'}n") // poznámka""", """x("a", "Den ${'$'}d")""")
            .forEach { assertTrue(it, jeText(it)) }
        listOf(
            """put("text", text) // Žádný háček""", """ * „Přidat“ je v "nabídce" """, """// "Vybrat fotku" """, """Log.w("Luna", "čtečka kódů")""",
            """throw IOException("není fotka") // vnitřní: jen do logu""", """"Časovač na ", // protokol""", """nadpis("Luna")""",
            """"https://a.cz/hledej"""",
        ).forEach { assertFalse(it, jeText(it)) }
        // Značka bez důvodu neplatí.
        assertTrue(jeText("""x("není fotka") // vnitřní:"""))
    }

    /** Řetězec s českým písmenem, nebo s velkým písmenem na začátku a dalším slovem. */
    private fun jeText(radek: String): Boolean {
        val kod = radek.trim()
        if (listOf("//", "/*", "*").any(kod::startsWith) || "Log." in kod) return false
        if (Regex("// (vnitřní: \\S.*|protokol)$").containsMatchIn(kod)) return false
        return Regex("\"((?:\\\\.|[^\"\\\\])*)\"").findAll(kod.substringBefore(" // ")).map { it.groupValues[1] }.any { text ->
            text.any { it.lowercaseChar() in CESKA } || Regex("^\\p{Lu}\\p{L}*[,:]? \\S").containsMatchIn(text)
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
