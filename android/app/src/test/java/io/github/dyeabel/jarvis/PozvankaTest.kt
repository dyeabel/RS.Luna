package io.github.dyeabel.jarvis

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class PozvankaTest {
    private val otisk = "ab".repeat(32)
    private val kod = "cd".repeat(16)
    private val dobra = "jarvis://sparovat?v=1&a=192.168.1.5&n=pc-doma&p=47800&o=$otisk&k=$kod"

    @Test
    fun precteKodOdJarvise() =
        assertEquals(Pozvanka("192.168.1.5", "pc-doma", 47800, otisk, kod), Pozvanka.precti(dobra))

    @Test
    fun ciziKodyOdmitne() {
        for (kod in listOf(
            "",
            "https://example.com",
            dobra.replace("v=1", "v=2"),
            dobra.replace("192.168.1.5", "zly.example.com"),
            dobra.replace("pc-doma", "pc/../x"),
            dobra.replace("47800", "0"),
            dobra.replace(otisk, "ab"),
            dobra.dropLast(1),
        )) {
            assertNull(kod, Pozvanka.precti(kod))
        }
    }

    @Test
    fun wavMaSpravnouHlavicku() {
        val soubor = wav(ByteArray(100))
        assertEquals(144, soubor.size)
        assertEquals("RIFF", soubor.copyOfRange(0, 4).decodeToString())
        assertEquals("WAVE", soubor.copyOfRange(8, 12).decodeToString())
        assertEquals(100, soubor[40].toInt())
    }
}
