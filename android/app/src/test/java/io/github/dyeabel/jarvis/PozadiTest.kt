package io.github.dyeabel.jarvis

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val TED = 1_798_000_000_000L
private const val SEKUNDA = 1_000L
private const val MINUTA = 60 * SEKUNDA
private const val HODINA = 60 * MINUTA

class PozadiTest {
    @Test
    fun coZeZpravyBudeOznameni() {
        fun zive(typ: String, dal: Boolean = false) = coUkazat(typ, id = 20, videno = 10, dal = dal, zive = true)
        assertEquals(Ukaz.ODPOVED, zive("jarvis"))
        assertEquals(Ukaz.PRIPSAT, zive("jarvis", dal = true))
        assertEquals(Ukaz.OZNAMENI, zive("oznameni"))
        assertEquals(Ukaz.OTAZKA, zive("otazka"))
        assertEquals(Ukaz.ZRUSIT_OTAZKU, zive("vyrizeno"))
        assertEquals(Ukaz.PRANI, zive("otevri"))
        for (typ in listOf("vy", "stav", "prace", "plan", "rozhovor", "obrazek", "neznámá")) {
            assertEquals(typ, Ukaz.NIC, zive(typ))
        }
        assertEquals(Ukaz.NIC, coUkazat("otevri", id = 20, videno = 10, dal = false, zive = false))
        // Starší počítač přání nečísluje.
        assertEquals(Ukaz.PRANI, coUkazat("otevri", id = 0, videno = 10, dal = false, zive = true))
        // Čekající otázka přijde po každém spojení znovu, i když ji telefon už viděl.
        assertEquals(Ukaz.OTAZKA, coUkazat("otazka", id = 5, videno = 10, dal = false, zive = false))
    }

    @Test
    fun zpravaSeUkazeJednou() {
        for (typ in listOf("jarvis", "oznameni")) {
            for (zive in listOf(true, false)) {
                assertEquals(Ukaz.NIC, coUkazat(typ, id = 9, videno = 10, dal = false, zive = zive))
                assertEquals(Ukaz.NIC, coUkazat(typ, id = 10, videno = 10, dal = true, zive = zive))
                assertNotEquals(Ukaz.NIC, coUkazat(typ, id = 11, videno = 10, dal = false, zive = zive))
            }
        }
    }

    @Test
    fun staryRozhovorPoZapnutiNepipa() {
        assertEquals(Ukaz.NIC, coUkazat("jarvis", id = 11, videno = 0, dal = false, zive = false))
        assertEquals(Ukaz.NIC, coUkazat("oznameni", id = 11, videno = 0, dal = false, zive = false))
        assertEquals(Ukaz.ODPOVED, coUkazat("jarvis", id = 11, videno = 0, dal = false, zive = true))
        assertEquals(Ukaz.OZNAMENI, coUkazat("oznameni", id = 11, videno = 0, dal = false, zive = true))
        assertEquals(Ukaz.ODPOVED, coUkazat("jarvis", id = 11, videno = 10, dal = false, zive = false))
    }

    @Test
    fun prodlevaRoste() {
        assertEquals(listOf(2_000L, 2_000L, 2_000L), listOf(0, 3, 50).map { prodleva(it, vepredu = true) })
        assertEquals(
            listOf(5L, 10L, 30L, 60L, 120L, 300L, 300L, 300L).map { it * SEKUNDA },
            (listOf(0, 1, 2, 3, 4, 5, 6, 1_000)).map { prodleva(it, vepredu = false) },
        )
    }

    @Test
    fun praniPlatiDesetMinut() {
        assertTrue(platiPrani(TED, TED))
        assertTrue(platiPrani(TED, TED + 9 * MINUTA + 59 * SEKUNDA))
        assertFalse(platiPrani(TED, TED + 10 * MINUTA))
        assertFalse(platiPrani(TED + SEKUNDA, TED))
    }

    @Test
    fun praniPrezijeOtevreniAplikace() {
        assertTrue(zustane("spojeni", TED, TED + 24 * HODINA))
        assertTrue(zustane("prani", TED, TED + 9 * MINUTA))
        assertFalse(zustane("prani", TED, TED + 10 * MINUTA))
        assertFalse(zustane("zpravy", TED, TED))
        assertFalse(zustane("pripominky", TED, TED))
    }

    @Test
    fun praniSeProvedeJednou() {
        val prani = Prani<String>()
        val budik = prani.pridej("budík", TED)
        val odkaz = prani.pridej("odkaz", TED)
        assertNotEquals(budik, odkaz)
        assertNull(prani.vezmi(budik + 1_000, TED))
        assertEquals("budík", prani.vezmi(budik, TED + MINUTA))
        assertNull(prani.vezmi(budik, TED + MINUTA))
        assertNull(prani.vezmi(odkaz, TED + 10 * MINUTA))
        // Po pádu aplikace nesmí staré oznámení ukázat na nové přání.
        val novejsi = Prani<String>()
        assertNotEquals(budik, novejsi.pridej("hudba", TED + MINUTA))
        assertNull(novejsi.vezmi(budik, TED + MINUTA))
    }

    @Test
    fun pripominkaZazniJednou() {
        val leky = Polozka(TED + 2 * MINUTA, "Připomínka: léky.")
        val plan = listOf(Polozka(TED, "Připomínka: zubař."), leky, Polozka(TED + 24 * HODINA, leky.text))
        assertEquals(leky, uzVPlanu(leky.text, TED, plan))
        assertEquals(leky, uzVPlanu(leky.text, TED + 7 * MINUTA, plan))
        assertNull(uzVPlanu(leky.text, TED + 7 * MINUTA + SEKUNDA, plan))
        assertNull(uzVPlanu("Připomínka: voda.", TED, plan))
        // Odloženou si uživatel přál později.
        assertNull(uzVPlanu(leky.text, TED, listOf(leky.copy(odlozena = true))))

        val ohlasene = listOf(Polozka(TED, "Připomínka: léky."), Polozka(TED, "Časovač na 10 minut skončil."))
        fun zaznelo(text: String, zive: Boolean, za: Long) = uzZaznelo(text, zive, TED + za, ohlasene) != null
        assertTrue(zaznelo("Připomínka: léky.", true, 3 * SEKUNDA))
        assertFalse(zaznelo("Připomínka: léky.", true, 24 * HODINA))
        assertFalse(zaznelo("Připomínka: léky.", true, 5 * MINUTA + SEKUNDA))
        assertTrue(zaznelo("Připomínka: léky.", false, 3 * HODINA))
        assertTrue(zaznelo("Zmeškaná připomínka, dnes v 8:00: léky.", true, 3 * HODINA))
        assertTrue(zaznelo("Časovač na 10 minut už dávno skončil.", true, 3 * HODINA))
        assertFalse(zaznelo("Připomínka: voda.", false, SEKUNDA))
        assertFalse(zaznelo("Zmeškaná připomínka, dnes v 8:00: voda.", false, SEKUNDA))
        assertFalse(zaznelo("Časovač na 5 minut už dávno skončil.", false, SEKUNDA))
    }

    @Test
    fun anglickaPripominkaZazniJednou() {
        val casovac = "The ten minute timer finished. It was for: The tea."
        val ohlasene = listOf(Polozka(TED, "Reminder: pills."), Polozka(TED, casovac))
        fun zaznelo(text: String, zive: Boolean, za: Long) = uzZaznelo(text, zive, TED + za, ohlasene) != null
        assertTrue(zaznelo("Reminder: pills.", true, 3 * SEKUNDA))
        assertFalse(zaznelo("Reminder: pills.", true, 24 * HODINA))
        assertTrue(zaznelo("Missed reminder, today at 8:00: pills.", true, 3 * HODINA))
        assertTrue(zaznelo("The ten minute timer finished a while ago. It was for: The tea.", true, 3 * HODINA))
        assertFalse(zaznelo("The ten minute timer finished a while ago. It was for: The tea.", true, 25 * HODINA))
        assertFalse(zaznelo("Missed reminder, today at 8:00: water.", false, SEKUNDA))
        assertFalse(zaznelo("The five minute timer finished a while ago.", false, SEKUNDA))
        // Stejná připomínka v jiné řeči je jiná.
        assertFalse(zaznelo("Zmeškaná připomínka, dnes v 8:00: pills.", true, SEKUNDA))
    }

    @Test
    fun pripominkaSePoznaVObouRecich() {
        for (text in listOf(
            "Připomínka: léky.",
            "Zmeškaná připomínka, dnes v 8:00: léky.",
            "Časovač na 10 minut skončil.",
            "Časovač na 10 minut už dávno skončil.",
            "Reminder: pills.",
            "Missed reminder, today at 8:00: pills.",
            "The ten minute timer finished.",
            "The one hour and five minute timer finished a while ago. It was for: eggs.",
        )) {
            assertTrue(text, jePripominka(text))
        }
        for (text in listOf("Okno se zavřelo.", "The build finished.", "The window you watch has closed.")) {
            assertFalse(text, jePripominka(text))
        }
        assertEquals("léky.", obsahPripominky("Připomínka: léky."))
        assertEquals("pills.", obsahPripominky("Reminder: pills."))
        assertNull(obsahPripominky("The ten minute timer finished."))
    }

    @Test
    fun ohlaseniStarsiNezDenUzNeumlci() {
        val ohlasene = listOf(Polozka(TED, "Připomínka: léky."), Polozka(TED, "Časovač na 10 minut skončil."))
        fun zaznelo(text: String, zive: Boolean, za: Long) = uzZaznelo(text, zive, TED + za, ohlasene) != null
        assertTrue(zaznelo("Časovač na 10 minut skončil.", false, 24 * HODINA - SEKUNDA))
        assertFalse(zaznelo("Časovač na 10 minut skončil.", false, 24 * HODINA))
        assertFalse(zaznelo("Časovač na 10 minut už dávno skončil.", true, 25 * HODINA))
        assertFalse(zaznelo("Zmeškaná připomínka, dnes v 8:00: léky.", true, 25 * HODINA))
    }

    @Test
    fun zodpovezenaOtazkaZmizi() {
        assertTrue(otazkaZmizela(ukazana = 5, dosla = null))
        assertTrue(otazkaZmizela(ukazana = 5, dosla = 6))
        assertFalse(otazkaZmizela(ukazana = 5, dosla = 5))
        assertFalse(otazkaZmizela(ukazana = null, dosla = null))
        assertFalse(otazkaZmizela(ukazana = null, dosla = 6))
    }

    @Test
    fun popisPraniRekneCoSeStane() {
        assertEquals(Veta(R.string.prani_budik, listOf("7:05")), popisPrani("budik", "budíček", 7, 5))
        assertEquals(Veta(R.string.prani_aplikace, listOf("Mapy")), popisPrani("aplikace", "Mapy", -1, -1))
        assertNull(popisPrani("nove", "", -1, -1))
    }
}
