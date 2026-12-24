package com.hive.messenger.transport

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test
import java.io.ByteArrayInputStream
import java.io.EOFException
import java.io.InputStream

class WifiDirectFramingTest {
    @Test
    fun `length is unsigned little endian and bounded`() {
        assertEquals(258, WifiDirectFraming.decodeLength(byteArrayOf(2, 1, 0, 0)))
        assertEquals(
            WifiDirectFraming.MAX_PAYLOAD,
            WifiDirectFraming.decodeLength(byteArrayOf(0, 0, 0, 4)),
        )
        assertThrows(IllegalArgumentException::class.java) {
            WifiDirectFraming.decodeLength(byteArrayOf(0, 0, 0, 0))
        }
        assertThrows(IllegalArgumentException::class.java) {
            WifiDirectFraming.decodeLength(byteArrayOf(1, 0, 0, 4))
        }
        assertThrows(IllegalArgumentException::class.java) {
            WifiDirectFraming.decodeLength(ByteArray(3))
        }
    }

    @Test
    fun `fragmented tcp stream reassembles frame`() {
        val payload = ByteArray(1000) { (it * 7).toByte() }
        val stream = FragmentedInputStream(WifiDirectFraming.encode(payload), maxRead = 3)
        assertArrayEquals(payload, WifiDirectFraming.readFrame(stream))
        assertNull(WifiDirectFraming.readFrame(stream))
    }

    @Test
    fun `two coalesced frames keep boundaries`() {
        val first = byteArrayOf(1, 2, 3)
        val second = ByteArray(300) { 9 }
        val bytes = WifiDirectFraming.encode(first) + WifiDirectFraming.encode(second)
        val stream = ByteArrayInputStream(bytes)
        assertArrayEquals(first, WifiDirectFraming.readFrame(stream))
        assertArrayEquals(second, WifiDirectFraming.readFrame(stream))
        assertNull(WifiDirectFraming.readFrame(stream))
    }

    @Test
    fun `truncated header and payload are errors not silent eof`() {
        assertThrows(EOFException::class.java) {
            WifiDirectFraming.readFrame(ByteArrayInputStream(byteArrayOf(1, 2)))
        }
        val encoded = WifiDirectFraming.encode(byteArrayOf(1, 2, 3, 4))
        assertThrows(EOFException::class.java) {
            WifiDirectFraming.readFrame(ByteArrayInputStream(encoded.copyOf(encoded.size - 1)))
        }
    }

    @Test
    fun `empty payload is not a valid wire frame`() {
        assertThrows(IllegalArgumentException::class.java) {
            WifiDirectFraming.encode(ByteArray(0))
        }
    }

    private class FragmentedInputStream(
        bytes: ByteArray,
        private val maxRead: Int,
    ) : InputStream() {
        private val delegate = ByteArrayInputStream(bytes)

        override fun read(): Int = delegate.read()

        override fun read(b: ByteArray, off: Int, len: Int): Int {
            if (len == 0) return 0
            return delegate.read(b, off, minOf(len, maxRead))
        }
    }
}
