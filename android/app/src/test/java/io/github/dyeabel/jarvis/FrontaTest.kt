package io.github.dyeabel.jarvis

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import java.net.InetAddress

class FrontaTest {
    @Test
    fun sama_odejde_jen_cerstva_a_jista() {
        val zprava = Cekajici(1_000_000, "/rekni", "application/json", "zavři Chrome")
        assertTrue(zprava.sama(1_000_000) && zprava.sama(1_000_000 + 10 * 60_000))
        assertFalse(zprava.sama(1_000_001 + 10 * 60_000))
        assertFalse(zprava.copy(jista = false).sama(1_000_000))
        // Hodiny mezitím někdo posunul zpátky.
        assertFalse(zprava.sama(999_999))
    }

    @Test
    fun pozna_domaci_sit() {
        fun jedna(a: String, b: String, bitu: Int) =
            stejnaSit(InetAddress.getByName(a).address, InetAddress.getByName(b).address, bitu)
        assertTrue(jedna("192.168.1.20", "192.168.1.5", 24))
        assertFalse(jedna("192.168.2.20", "192.168.1.5", 24))
        assertTrue(jedna("192.168.2.20", "192.168.1.5", 16))
        assertEquals(listOf(true, false), listOf(27, 26).map { !jedna("10.0.0.70", "10.0.0.100", it) })
        assertFalse(jedna("fe80::1", "192.168.1.5", 0))
    }
}
