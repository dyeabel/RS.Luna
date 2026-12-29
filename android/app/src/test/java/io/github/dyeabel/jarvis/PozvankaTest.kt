package io.github.dyeabel.jarvis

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import java.time.ZoneId

class PozvankaTest {
    private val otisk = "ab".repeat(32)
    private val kod = "cd".repeat(16)
    private val dobra = "jarvis://sparovat?v=1&a=192.168.1.5&n=pc-doma&p=47800&o=$otisk&k=$kod"

    @Test
    fun precteKodOdLuny() =
        assertEquals(Pozvanka("192.168.1.5", "pc-doma", 47800, otisk, kod), Pozvanka.precti(dobra))

    @Test
    fun precteAdresuMimoDomov() {
        val kod = Pozvanka.precti(dobra.replace("&o=", "&m=100.101.7.8&o="))
        assertEquals("100.101.7.8", kod?.venku)
        assertNull(Pozvanka.precti(dobra.replace("&o=", "&m=zly.example.com&o=")))
        val tunel = "pc.tail1.ts.net:443"
        assertEquals(tunel, Pozvanka.precti(dobra.replace("&o=", "&t=$tunel&o="))?.tunel)
        for (zly in listOf("pc.ts.net", "pc.ts.net:0", "pc.ts.net:70000", "pc/a:443", "a@pc.net:443")) {
            assertFalse(zly, Pozvanka.jeTunel(zly))
        }
        assertTrue(Pozvanka.jeVenku("") && !Pozvanka.jeVenku("a/b"))
    }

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

    @Test
    fun planDrziCoJesteNezaznelo() {
        val stary = Polozka(100, "starý")
        val dluh = Polozka(190, "dluh")
        val novy = Polozka(300, "nový")
        // Bez spojení zůstane, co mělo zaznít, a z budoucnosti jen to, co je v novém plánu.
        assertEquals(listOf(dluh, novy), novyPlan(listOf(novy), listOf(dluh, Polozka(250, "zrušený")), 0, 200, false))
        // Naživo to řekne Luna.
        assertEquals(listOf(novy), novyPlan(listOf(novy), listOf(dluh), 0, 200, true))
        // Už ohlášené se nevrátí, ani když je v plánu pořád.
        assertEquals(listOf(novy), novyPlan(listOf(stary, novy), emptyList(), 100, 101, false))
    }

    @Test
    fun odlozenaPripominkaNovyPlanPrezije() {
        val odlozena = Polozka(500, "léky", odlozena = true)
        val novy = Polozka(300, "nový")
        for (naZive in listOf(true, false)) {
            assertEquals(listOf(novy, odlozena), novyPlan(listOf(novy), listOf(odlozena), 0, 200, naZive))
        }
    }

    @Test
    fun zrusenaPripominkaZahodiIOdlozenou() {
        zrusenaZahodiOdlozenou("Připomínka: léky.", "Čaj je hotový.")
        zrusenaZahodiOdlozenou("Reminder: pills.", "The ten minute timer finished.")
    }

    private fun zrusenaZahodiOdlozenou(text: String, casovace: String) {
        val odlozena = Polozka(500, text, odlozena = true)
        val zitra = Polozka(900, text)
        val jina = Polozka(300, "Připomínka: zubař.")
        for (naZive in listOf(true, false)) {
            fun plan(nove: List<Polozka>, stare: List<Polozka>) = novyPlan(nove, stare, 0, 200, naZive)
            assertEquals(listOf(jina), plan(listOf(jina), listOf(odlozena, zitra)))
            // Připomínka platí dál, jen se posunula.
            val posunuta = zitra.copy(kdy = 950)
            assertEquals(listOf(odlozena, posunuta), plan(listOf(posunuta), listOf(odlozena, zitra)))
            // Jednorázová po ohlášení v plánu není a o zrušení to nic neříká.
            assertEquals(listOf(jina, odlozena), plan(listOf(jina), listOf(odlozena)))
            // Časovač se stejným názvem může prostě doběhnout.
            val casovac = Polozka(500, casovace, odlozena = true)
            assertEquals(listOf(casovac), plan(emptyList(), listOf(casovac, casovac.copy(kdy = 900, odlozena = false))))
        }
        // Odložená, která už měla zaznít, zmizí taky.
        assertEquals(emptyList<Polozka>(), novyPlan(emptyList(), listOf(odlozena.copy(kdy = 150), zitra), 0, 200, false))
    }

    @Test
    fun konecVetyPoznaPodleTicha() {
        fun stav(vararg useky: Pair<Int, Float>) = Odmlka().also { odmlka ->
            useky.forEach { (kolik, hlasitost) -> repeat(kolik) { odmlka.kus(hlasitost) } }
        }.stav
        assertEquals(Odmlka.Stav.DOMLUVENO, stav(5 to 0.1f, 15 to 0.5f, 20 to 0.1f))
        // Nádech uprostřed věty není konec.
        assertEquals(Odmlka.Stav.POSLOUCHA, stav(5 to 0.1f, 15 to 0.5f, 15 to 0.1f, 5 to 0.5f, 15 to 0.1f))
        // Větrák ani ticho nejsou řeč.
        assertEquals(Odmlka.Stav.NIC, stav(70 to 0.4f))
        assertEquals(Odmlka.Stav.NIC, stav(70 to 0f))
        // Nad větrákem řeč pozná taky, i když uživatel spustí hned.
        assertEquals(Odmlka.Stav.DOMLUVENO, stav(10 to 0.65f, 2 to 0.35f, 10 to 0.65f, 20 to 0.35f))
    }

    @Test
    fun rozhovorPokracujeAzPoOdpovedi() {
        fun Hovor.cekej(kolik: Int, pracuje: Boolean = false, mluvi: Boolean = false) = (1..kolik).any { kus(pracuje, mluvi) }
        val hovor = Hovor()
        hovor.odeslano()
        assertFalse(hovor.cekej(100))
        assertTrue(hovor.prepsano(prazdne = false, rozlouceni = false))
        assertFalse(hovor.cekej(200, pracuje = true))
        hovor.odezva()
        // Dokud Luna mluví, slyšel by mikrofon ji.
        assertFalse(hovor.cekej(200, mluvi = true))
        assertTrue(hovor.cekej(6))
        // Odezva může předběhnout přepis.
        hovor.odeslano()
        hovor.odezva()
        assertFalse(hovor.cekej(10))
        hovor.prepsano(prazdne = false, rozlouceni = false)
        assertTrue(hovor.cekej(6))
        // Povel beze slov rozhovor nezastaví.
        hovor.odeslano()
        hovor.prepsano(prazdne = false, rozlouceni = false)
        assertFalse(hovor.cekej(40))
        assertTrue(hovor.cekej(10))
        // Rozloučení a dvakrát za sebou jen hluk ho ukončí.
        assertFalse(hovor.prepsano(prazdne = false, rozlouceni = true))
        assertTrue(hovor.prepsano(prazdne = true, rozlouceni = false))
        assertFalse(hovor.prepsano(prazdne = true, rozlouceni = false))
    }

    @Test
    fun casJePodleHodinTelefonu() {
        val praha = ZoneId.of("Europe/Prague")
        assertEquals(1_798_095_600_000, kdyJe("2026-12-24 08:00:00", praha))
        assertEquals(3_600_000L * 24 * 200 - 3_600_000, kdyJe("2027-07-12 08:00:00", praha)!! - 1_798_095_600_000)
        assertNull(kdyJe("zítra", praha))
    }

    @Test
    fun hlasitostRozliseTichoARec() {
        fun zvuk(vyska: Int) = ByteArray(3200) { if (it % 2 == 0) (vyska and 0xFF).toByte() else (vyska shr 8).toByte() }
        assertEquals(0f, hlasitost(ByteArray(3200), 3200), 0f)
        assertEquals(0f, hlasitost(ByteArray(0), 0), 0f)
        assertEquals(0.5f, hlasitost(zvuk(600), 3200), 0.1f)
        assertEquals(1f, hlasitost(zvuk(Short.MAX_VALUE.toInt()), 3200), 0f)
    }
}
