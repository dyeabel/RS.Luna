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

/** Nahrává od vytvoření do [konec], nejdéle dvě minuty. */
@SuppressLint("MissingPermission") // Povolení ověřuje MainActivity před vytvořením.
class Nahravka {
    private val mikrofon: AudioRecord
    private val zvuk = ByteArrayOutputStream()
    private val vlakno: Thread

    @Volatile
    private var bezi = true

    /** Jak hlasitý je právě mikrofon, od 0 do 1. */
    @Volatile
    var hlasitost = 0f
        private set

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
        check(mikrofon.state == AudioRecord.STATE_INITIALIZED) { "mikrofon není volný" }
        mikrofon.startRecording()
        vlakno = thread(name = "nahravka") {
            val kus = ByteArray(3200)
            while (bezi && zvuk.size() < VZORKU * 2 * 120) {
                val precteno = mikrofon.read(kus, 0, kus.size)
                if (precteno <= 0) break
                zvuk.write(kus, 0, precteno)
                hlasitost = hlasitost(kus, precteno)
            }
        }
    }

    /** Vrátí WAV, nebo `null`, když zvuk nestojí za přepis. */
    fun konec(): ByteArray? {
        bezi = false
        vlakno.join()
        mikrofon.stop()
        mikrofon.release()
        return zvuk.toByteArray().takeIf { it.size > VZORKU / 2 }?.let(::wav)
    }
}

/** Přehrává jednu odpověď, další ji nahradí. */
class Prehravac {
    private var hraje: MediaPlayer? = null

    fun prehraj(wav: ByteArray, rychlost: Float) {
        ticho()
        hraje = MediaPlayer().apply {
            setDataSource(Pamet(wav))
            setOnCompletionListener { ticho() }
            prepare()
            start()
            if (rychlost != 1f) playbackParams = playbackParams.setSpeed(rychlost)
        }
    }

    fun ticho() {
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
