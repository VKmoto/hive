package com.hive.messenger.transport

import java.io.EOFException
import java.io.InputStream

/**
 * Кадрирование TCP-потока Wi-Fi Direct Roy: 4 байта длины (u32 LE) + payload.
 *
 * TCP не сохраняет границы записей: заголовок и payload могут прийти частями
 * или склеиться с следующим кадром. readFrame читает ровно заголовок, затем
 * ровно payload, поэтому следующий вызов начинается с границы следующего кадра.
 */
object WifiDirectFraming {
    const val MAX_PAYLOAD: Int = 64 * 1024 * 1024

    fun encode(data: ByteArray): ByteArray {
        require(data.isNotEmpty()) { "Empty payload" }
        require(data.size <= MAX_PAYLOAD) { "Payload too large" }
        val frame = ByteArray(4 + data.size)
        val size = data.size
        frame[0] = (size and 0xFF).toByte()
        frame[1] = ((size shr 8) and 0xFF).toByte()
        frame[2] = ((size shr 16) and 0xFF).toByte()
        frame[3] = ((size shr 24) and 0xFF).toByte()
        System.arraycopy(data, 0, frame, 4, size)
        return frame
    }

    fun decodeLength(header: ByteArray): Int {
        require(header.size == 4) { "Header must be 4 bytes" }
        val value = (header[0].toLong() and 0xFF) or
            ((header[1].toLong() and 0xFF) shl 8) or
            ((header[2].toLong() and 0xFF) shl 16) or
            ((header[3].toLong() and 0xFF) shl 24)
        require(value in 1..MAX_PAYLOAD.toLong()) { "Invalid frame length: $value" }
        return value.toInt()
    }

    /** Читает один кадр. Возвращает null только при чистом EOF на границе кадра. */
    fun readFrame(input: InputStream): ByteArray? {
        val header = ByteArray(4)
        val first = input.read()
        if (first < 0) return null
        header[0] = first.toByte()
        readExact(input, header, 1, 3)
        val length = decodeLength(header)
        val payload = ByteArray(length)
        readExact(input, payload, 0, length)
        return payload
    }

    private fun readExact(input: InputStream, buffer: ByteArray, offset: Int, count: Int) {
        var position = offset
        val end = offset + count
        while (position < end) {
            val read = input.read(buffer, position, end - position)
            if (read <= 0) throw EOFException("Truncated frame")
            position += read
        }
    }
}
