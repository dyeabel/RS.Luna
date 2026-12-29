package io.github.dyeabel.jarvis

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaDataSource
import android.media.MediaPlayer
import android.media.MediaRecorder
import java.io.ByteArrayOutputStream
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.concurrent.thread
import kotlin.math.log10
import kotlin.math.sqrt

private const val VZORKU = 16_000

/** Hlavička WAV pro 16bitový mono zvuk a za ní samotný zvuk. */
fun wav(zvuk: ByteArray): ByteArray =
    ByteBuffer.allocate(44 + zvuk.size).order(ByteOrder.LITTLE_ENDIAN)
        .put("RIFF".toByteArray()).putInt(36 + zvuk.size).put("WAVEfmt ".toByteArray())
        .putInt(16).putShort(1).putShort(1).putInt(VZORKU).putInt(VZORKU * 2)
        .putShort(2).putShort(16)
        .put("data".toByteArray()).putInt(zvuk.size).put(zvuk)
        .array()

/** Hlasitost 16bitového zvuku od 0 do 1. Běžná řeč vychází kolem poloviny. */
fun hlasitost(zvuk: ByteArray, delka: Int): Float {
    val vzorky = ByteBuffer.wrap(zvuk, 0, delka).order(ByteOrder.LITTLE_ENDIAN).asShortBuffer()
    if (!vzorky.hasRemaining()) return 0f
    var soucet = 0.0
    val pocet = vzorky.remaining()
    while (vzorky.hasRemaining()) vzorky.get().toDouble().let { soucet += it * it }
    val decibely = 20 * log10(sqrt(soucet / pocet).coerceAtLeast(1.0) / Short.MAX_VALUE)
    return ((decibely + 60) / 50).toFloat().coerceIn(0f, 1f)
}

/**
 * Pozná konec věty, když uživatel nedrží tlačítko. Dostává hlasitost po desetinách vteřiny.
 * Řeč se od hluku místnosti pozná podle toho, o kolik ho převyšuje.
 * Po [nejdele] kusech bez řeči to vzdá.
 */
class Odmlka(private val nejdele: Int = 70) {
    enum class Stav { POSLOUCHA, DOMLUVENO, NIC }

    private var hluk = 1f
    private var celkem = 0
    private var reci = 0
    private var ticha = 0

    @Volatile
    var stav = Stav.POSLOUCHA
        private set

    fun kus(hlasitost: Float) {
        hluk = minOf(hluk + 0.002f, hlasitost)
        celkem++
        if (hlasitost > maxOf(hluk + 0.16f, 0.25f)) {
            reci++
            ticha = 0
        } else {
            ticha++
        }
        // Dvě vteřiny, ať se dá uprostřed věty nadechnout.
        if (reci >= 3 && ticha >= 20) stav = Stav.DOMLUVENO
        if (reci < 3 && celkem >= nejdele) stav = Stav.NIC
    }
}

/** Nahrává od vytvoření do [konec], nejdéle dvě minuty. */
@SuppressLint("MissingPermission") // Povolení ověřuje MainActivity před vytvořením.
class Nahravka(cekat: Int = 70) {
    private val mikrofon: AudioRecord
    private val zvuk = ByteArrayOutputStream()
    private val vlakno: Thread

    @Volatile
    private var bezi = true

    /** Jak hlasitý je právě mikrofon, od 0 do 1. */
    @Volatile
    var hlasitost = 0f
        private set

    val odmlka = Odmlka(cekat)

    init {
        val format = AudioFormat.ENCODING_PCM_16BIT
        val nejmene = AudioRecord.getMinBufferSize(VZORKU, AudioFormat.CHANNEL_IN_MONO, format)
        mikrofon = AudioRecord(
            MediaRecorder.AudioSource.VOICE_RECOGNITION,
            VZORKU,
            AudioFormat.CHANNEL_IN_MONO,
            format,
            maxOf(nejmene, VZORKU),
        )
        check(mikrofon.state == AudioRecord.STATE_INITIALIZED) { "mikrofon není volný" } // vnitřní: obrazovka řekne vlastní důvod
        mikrofon.startRecording()
        vlakno = thread(name = "nahravka") {
            val kus = ByteArray(3200)
            while (bezi && zvuk.size() < VZORKU * 2 * 120) {
                val precteno = mikrofon.read(kus, 0, kus.size)
                if (precteno <= 0) break
                zvuk.write(kus, 0, precteno)
                hlasitost = hlasitost(kus, precteno)
                odmlka.kus(hlasitost)
            }
        }
    }

    /** Skončila sama? Po dvou minutách, nebo když mikrofon přestal dávat zvuk. */
    val dobehla get() = !vlakno.isAlive

    /** Vrátí WAV, nebo `null`, když zvuk nestojí za přepis. */
    fun konec(): ByteArray? {
        bezi = false
        vlakno.join()
        mikrofon.stop()
        mikrofon.release()
        return zvuk.toByteArray().takeIf { it.size > VZORKU / 2 }?.let(::wav)
    }
}

/** Přehrává odpovědi jednu po druhé. Volá se jen z hlavního vlákna. */
class Prehravac(private val rychlost: () -> Float) {
    private class Rec(val wav: ByteArray, val plati: () -> Boolean)

    private var hraje: MediaPlayer? = null
    private val fronta = ArrayDeque<Rec>()

    /** Kolikrát už bylo umlčeno. Co se začalo stahovat předtím, se už nepřehraje. */
    @Volatile
    var umlceno = 0
        private set

    val mluvi get() = hraje != null

    /** Zařadí odpověď. Když na ni přijde řada a už neplatí, přeskočí ji. */
    fun prehraj(wav: ByteArray, plati: () -> Boolean) {
        fronta += Rec(wav, plati)
        if (hraje == null) dalsi()
    }

    private fun dalsi() {
        hraje?.release()
        hraje = null
        while (hraje == null) {
            val rec = fronta.removeFirstOrNull() ?: return
            if (rec.plati()) hraje = spust(rec.wav)
        }
    }

    /** `null`, když zvuk přehrát nejde. Další odpovědi kvůli tomu čekat nesmí. */
    private fun spust(wav: ByteArray): MediaPlayer? {
        val prehravac = MediaPlayer()
        return runCatching {
            prehravac.apply {
                setDataSource(Pamet(wav))
                setOnCompletionListener { if (it === hraje) dalsi() }
                prepare()
                start()
                rychlost().let { if (it != 1f) playbackParams = playbackParams.setSpeed(it) }
            }
        }.onFailure { prehravac.release() }.getOrNull()
    }

    /** Umlčí, co hraje, a zahodí, co čeká. */
    fun ticho() {
        umlceno++
        fronta.clear()
        hraje?.release()
        hraje = null
    }

    private class Pamet(private val data: ByteArray) : MediaDataSource() {
        override fun getSize() = data.size.toLong()
        override fun close() = Unit
        override fun readAt(od: Long, kam: ByteArray, posun: Int, kolik: Int): Int {
            if (od >= data.size) return -1
            val cast = minOf(kolik, data.size - od.toInt())
            data.copyInto(kam, posun, od.toInt(), od.toInt() + cast)
            return cast
        }
    }
}
