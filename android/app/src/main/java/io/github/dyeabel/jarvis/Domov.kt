package io.github.dyeabel.jarvis

import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities.NET_CAPABILITY_NOT_VPN
import android.net.NetworkCapabilities.TRANSPORT_CELLULAR
import android.net.NetworkCapabilities.TRANSPORT_ETHERNET
import android.net.NetworkCapabilities.TRANSPORT_VPN
import android.net.NetworkCapabilities.TRANSPORT_WIFI
import android.net.NetworkRequest
import android.os.Build
import java.net.InetAddress

/** Kratší nepřítomnost je jen výpadek Wi‑Fi. Zkouška v emulátoru tak dlouho nečeká. */
private val VYPADEK_MS = if (BuildConfig.DEBUG) 5_000L else 5 * 60_000L

/** Jsou obě adresy v jedné síti, když se shoduje prvních [bitu] bitů? */
fun stejnaSit(a: ByteArray, b: ByteArray, bitu: Int): Boolean =
    a.size == b.size && a.indices.all { i ->
        val maska = 0xff shl (8 - (bitu - 8 * i).coerceIn(0, 8))
        (a[i].toInt() xor b[i].toInt()) and maska and 0xff == 0
    }

/**
 * Pozná příchod domů podle toho, že telefon byl na jiné síti a teď se dovolal počítače přímo
 * v té domácí. Polohu ani jméno Wi‑Fi k tomu nečte a nic o tom, kde byl, nikam neposílá.
 *
 * Hlídá, jen když na příchod něco čeká.
 */
class Domov(private val kde: Context) {
    private val volby = Volby(kde)
    private val site = kde.getSystemService(ConnectivityManager::class.java)

    /** Podívá se, kde telefon je. Volá se mimo hlavní vlákno, [prave] je úloha, která k tomu vedla. */
    fun over(prave: Int = 0) = synchronized(ZAMEK) {
        val pocitac = Pocitac.nacti(volby.pamet)
        if (pocitac == null || !volby.cekaDoma) {
            volby.prycOd = 0
            return
        }
        val ted = System.currentTimeMillis()
        val domaci = sit(TRANSPORT_WIFI) ?: sit(TRANSPORT_ETHERNET)
        val spojeni = Spojeni(pocitac, kde::rec)
        when {
            domaci != null && spojeni.jeDoma() -> {
                if (volby.prycOd > 0 && ted - volby.prycOd >= VYPADEK_MS) {
                    // Když se to nepovede, zkusí se to příště.
                    val pripominky = runCatching { spojeni.prichod() }.getOrNull() ?: return
                    Upozorneni(kde).prisel(pripominky)
                }
                volby.prycOd = 0
            }
            // Úplně bez sítě nebo doma s vypnutým počítačem se nic nepozná.
            volby.prycOd == 0L && jeJinde(domaci, pocitac.adresa) -> volby.prycOd = ted
        }
        cekejNaZmenu(if (domaci == null) TRANSPORT_WIFI else TRANSPORT_CELLULAR, prave)
    }

    private fun jeJinde(wifi: Network?, pocitac: String): Boolean {
        if (wifi == null) return sit(TRANSPORT_CELLULAR) != null
        val adresy = site.getLinkProperties(wifi)?.linkAddresses.orEmpty()
        val doma = InetAddress.getByName(pocitac).address
        return adresy.isNotEmpty() && adresy.none { stejnaSit(it.address.address, doma, it.prefixLength) }
    }

    @Suppress("DEPRECATION") // Náhrada sítě jen hlásí, zeptat se jí nejde.
    private fun sit(druh: Int): Network? =
        site.allNetworks.find {
            // VPN se hlásí i jako síť, po které jede.
            val sit = site.getNetworkCapabilities(it)
            sit != null && sit.hasTransport(druh) && !sit.hasTransport(TRANSPORT_VPN)
        }

    /**
     * Systém aplikaci probudí, až telefon přejde na síť jiného [druhu]. Mobilní data bývají
     * zapnutá pořád, rozhoduje proto síť, kterou právě používá, a tou se řídí úlohy.
     */
    private fun cekejNaZmenu(druhu: Int, prave: Int) {
        val uloha = if (druhu == TRANSPORT_WIFI) Upozorneni.NA_WIFI else Upozorneni.MIMO_WIFI
        val prace = kde.getSystemService(JobScheduler::class.java)
        // Úlohu, která právě běží, by nové naplánování ukončilo. Zbytek dožene pravidelná kontrola.
        if (uloha == prave || prace.getPendingJob(uloha) != null) return
        val sit = NetworkRequest.Builder().addTransportType(druhu).removeCapability(NET_CAPABILITY_NOT_VPN).build()
        val plan = JobInfo.Builder(uloha, ComponentName(kde, Dohled::class.java))
            .setRequiredNetwork(sit)
            .setPersisted(true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) plan.setExpedited(true)
        prace.schedule(plan.build())
    }

    private companion object {
        val ZAMEK = Any()
    }
}
