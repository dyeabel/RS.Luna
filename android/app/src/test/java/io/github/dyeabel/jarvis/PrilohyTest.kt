package io.github.dyeabel.jarvis

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.util.Locale

class PrilohyTest {
    @Test
    fun odkazJeJenSamotnaAdresa() {
        assertTrue(jeOdkaz(" https://www.idnes.cz/a?b=1 "))
        assertTrue(jeOdkaz("http://a.cz"))
        listOf("https://", "mrkni na https://a.cz", "javascript:alert(1)", "a.cz", "").forEach { assertFalse(it, jeOdkaz(it)) }
        assertEquals("idnes.cz", Priloha.Text("https://www.idnes.cz/zpravy/domaci").popis)
        assertEquals("První řádek", Priloha.Text("První řádek\nDruhý").popis)
    }

    @Test
    fun fotkaSeZmensiAVelikostSedi() {
        assertEquals(1568 to 1176, zmensi(4000, 3000, 1568))
        assertEquals(1 to 1568, zmensi(1, 9000, 1568))
        assertEquals(800 to 600, zmensi(800, 600, 1568))
    }

    @Test
    fun aplikaceSeNajdePodleJmena() {
        val vsechny = listOf("YouTube Music", "YouTube", "Spotify", "Mapy.cz", "Google Mapy").map { it to it }
        listOf("youtube" to "YouTube", "Spotify" to "Spotify", "mapy" to "Mapy.cz", "YouTube Music" to "YouTube Music").forEach { (rekl, je) ->
            assertEquals(je, vyberAplikaci(rekl, vsechny))
        }
        listOf("Deezer", "", "?").forEach { assertEquals(null, vyberAplikaci(it, vsechny)) }
    }

    @Test
    fun budikBereJenSkutecnyCas() {
        listOf(Triple(0, 0, emptyList()), Triple(23, 59, listOf(1, 7))).forEach { (h, m, dny) -> assertTrue("$h:$m $dny", platnyBudik(h, m, dny)) }
        listOf(
            Triple(24, 0, emptyList()), Triple(-1, 0, emptyList()), Triple(7, 60, emptyList()), Triple(7, -1, emptyList()),
            Triple(7, 0, listOf(0)), Triple(7, 0, listOf(2, 8)),
        ).forEach { (h, m, dny) -> assertFalse("$h:$m $dny", platnyBudik(h, m, dny)) }
        listOf(1, 600, 86_400).forEach { assertTrue("$it", platnyCasovac(it)) }
        listOf(0, -5, 86_401).forEach { assertFalse("$it", platnyCasovac(it)) }
    }

    @Test
    fun souborSePopise() {
        listOf(1 to "1 kB", 2048 to "2 kB", 20 * 1024 * 1024 to "20,0 MB", 1_600_000 to "1,5 MB").forEach { (kolik, popis) ->
            assertEquals(popis, velikost(kolik, Locale.forLanguageTag("cs")))
            assertEquals(popis.replace(',', '.'), velikost(kolik, Locale.ENGLISH))
        }
        assertTrue(jdeCist("Smlouva.PDF"))
        listOf("hra.apk", "pdf", "").forEach { assertFalse(it, jdeCist(it)) }
        assertEquals(R.string.napad_shrn, napady(listOf(Priloha.Soubor("a.docx", ByteArray(1)))).first())
        assertEquals(R.string.napad_uloz, napady(listOf(Priloha.Soubor("a.zip", ByteArray(1)))).first())
    }

    @Test
    fun jmenoObrazkuJdeUlozit() {
        assertEquals("Luna hroch s čepicí v zimě", jmenoObrazku("hroch s čepicí: v zimě?"))
        assertEquals("Luna", jmenoObrazku("../"))
        assertEquals(65, jmenoObrazku("a".repeat(200)).length)
    }
}
