package com.hive.messenger.audio

import android.annotation.SuppressLint
import android.media.AudioFormat
import android.media.AudioRecord
import android.media.MediaRecorder
import java.io.ByteArrayOutputStream

/**
 * Захват PCM с микрофона для голосовых заметок (спецификация v2.1,
 * раздел 4.1: голосовые заметки — Opus).
 *
 * Пишет 16-бит моно PCM в буфер; [stop] возвращает байты, которые
 * клиент конвертирует в f32 и отдаёт ядру ([com.hive.messenger.core.encodeVoiceNote]).
 *
 * Требует разрешение RECORD_AUDIO (проверяется на стороне UI).
 *
 * @param sampleRate частота дискретизации (Гц), по умолчанию 48000.
 */
class VoiceRecorder(private val sampleRate: Int = 48_000) {

    private var recorder: AudioRecord? = null
    private val buffer = ByteArrayOutputStream()
    private var thread: Thread? = null

    /** Идёт ли запись. */
    val isRecording: Boolean
        get() = recorder != null

    /**
     * Начинает запись. Бросает [SecurityException], если нет разрешения
     * RECORD_AUDIO (проверяется вызывающей стороной).
     */
    @SuppressLint("MissingPermission")
    fun start() {
        if (recorder != null) return
        val minBuf = AudioRecord.getMinBufferSize(
            sampleRate,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
        )
        if (minBuf <= 0) {
            throw IllegalStateException("unsupported sample rate: $sampleRate")
        }
        val rec = AudioRecord(
            MediaRecorder.AudioSource.MIC,
            sampleRate,
            AudioFormat.CHANNEL_IN_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
            minBuf * 2,
        )
        if (rec.state != AudioRecord.STATE_INITIALIZED) {
            rec.release()
            throw IllegalStateException("AudioRecord init failed")
        }
        recorder = rec
        buffer.reset()
        rec.startRecording()
        // Читаем в отдельном потоке, пока не остановят.
        thread = Thread {
            val chunk = ByteArray(minBuf)
            while (recorder != null) {
                val n = rec.read(chunk, 0, chunk.size)
                if (n > 0) {
                    synchronized(buffer) {
                        buffer.write(chunk, 0, n)
                    }
                }
            }
        }.apply { isDaemon = true }
        thread?.start()
    }

    /**
     * Останавливает запись и возвращает captured PCM (16-бит LE моно).
     * Повторный вызов после [stop] — пустой массив.
     */
    fun stop(): ByteArray {
        val rec = recorder ?: return ByteArray(0)
        recorder = null
        thread?.join()
        thread = null
        rec.stop()
        rec.release()
        synchronized(buffer) {
            return buffer.toByteArray()
        }
    }

    /**
     * Конвертирует 16-бит LE PCM в f32 (диапазон [-1, 1]) для ядра.
     */
    fun toFloatArray(pcm16: ByteArray): FloatArray {
        val count = pcm16.size / 2
        val out = FloatArray(count)
        for (i in 0 until count) {
            val lo = pcm16[i * 2].toInt() and 0xFF
            val hi = pcm16[i * 2 + 1].toInt()
            val sample = (hi shl 8) or lo // знаковое int16
            out[i] = sample / 32768.0f
        }
        return out
    }
}