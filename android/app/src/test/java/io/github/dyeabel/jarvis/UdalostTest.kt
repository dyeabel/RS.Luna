package io.github.dyeabel.jarvis

import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.util.Locale
import org.junit.Assert.assertEquals
import org.junit.Test

class UdalostTest {
    private val porada = Udalost.nova(LocalDateTime.of(2026, 12, 25, 13, 20))

    @Test
    fun nova_zacne_v_celou_hodinu() {
        assertEquals(LocalDateTime.of(2026, 12, 25, 14, 0), porada.od)
        assertEquals(LocalDateTime.of(2026, 12, 26, 9, 0), Udalost.nova(LocalDateTime.of(2026, 12, 25, 22, 40)).od)
        assertEquals(LocalDateTime.of(2026, 12, 25, 9, 0), Udalost.nova(LocalDateTime.of(2026, 12, 25, 2, 5)).od)
    }

    @Test
    fun den_je_v_jazyce_aplikace() {
        val den = LocalDate.of(2026, 1, 2)
        assertEquals("pátek 2. 1. 2026", den.slovy(Locale.forLanguageTag("cs")))
        assertEquals("Friday, 2 January 2026", den.slovy(Locale.forLanguageTag("en")))
    }

    @Test
    fun posun_nemeni_delku() {
        val zitra = porada.sKoncem(LocalTime.of(15, 30)).sDnem(LocalDate.of(2026, 12, 26)).sZacatkem(LocalTime.of(9, 15))
        assertEquals(LocalDateTime.of(2026, 12, 26, 9, 15), zitra.od)
        assertEquals(LocalDateTime.of(2026, 12, 26, 10, 45), zitra.konec)
    }

    @Test
    fun konec_pred_zacatkem_je_az_druhy_den() {
        assertEquals(LocalDateTime.of(2026, 12, 26, 1, 0), porada.sKoncem(LocalTime.of(1, 0)).konec)
    }

    @Test
    fun cely_den_konci_o_pulnoci() {
        val den = porada.sCelymDnem(true)
        assertEquals(LocalDateTime.of(2026, 12, 25, 0, 0), den.od)
        assertEquals(LocalDateTime.of(2026, 12, 26, 0, 0), den.konec)
        assertEquals(LocalDate.of(2026, 12, 25), den.posledniDen)
        val delsi = den.sPoslednimDnem(LocalDate.of(2026, 12, 28))
        assertEquals(LocalDate.of(2026, 12, 28), delsi.posledniDen)
        // Dřív než první den skončit nemůže.
        assertEquals(den.od.toLocalDate(), delsi.sPoslednimDnem(LocalDate.of(2026, 12, 1)).posledniDen)
        assertEquals(LocalDateTime.of(2026, 12, 25, 10, 0), den.sCelymDnem(false).konec)
    }
}
