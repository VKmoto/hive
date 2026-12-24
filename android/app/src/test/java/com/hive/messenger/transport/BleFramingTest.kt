package com.hive.messenger.transport

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class BleFramingTest {
    @Test
    fun `chunk splits by mtu and accept reassembles exact bytes`() {
        val framing = BleFraming()
        val payload = ByteArray(1000) { (it * 31).toByte() }
        val frames = framing.chunk(payload, mtu = 23)
        assertEquals(53, frames.size) // capacity 19 байт при MTU 23.
        assertTrue(frames.all { it.size <= 20 })
        for (frame in frames.dropLast(1)) {
            assertTrue((frame[0].toInt() and 0x80) != 0)
        }
        assertTrue((frames.last()[0].toInt() and 0x80) == 0)

        var assembled: ByteArray? = null
        for ((index, frame) in frames.withIndex()) {
            val result = framing.accept(frame)
            if (index < frames.lastIndex) assertNull(result) else assembled = result
        }
        assertArrayEquals(payload, assembled)
    }

    @Test
    fun `large mtu caps chunk at 127 and single byte roundtrips`() {
        val framing = BleFraming()
        val big = ByteArray(300) { 7 }
        val frames = framing.chunk(big, mtu = 1024)
        assertEquals(3, frames.size)
        assertTrue(frames.all { it.size <= 1 + BleFraming.MAX_CHUNK })

        val single = byteArrayOf(42)
        val one = framing.chunk(single, mtu = 23)
        assertEquals(1, one.size)
        assertArrayEquals(single, framing.accept(one[0]))
    }

    @Test
    fun `two messages back to back do not mix buffers`() {
        val framing = BleFraming()
        val first = byteArrayOf(1, 2, 3)
        val second = byteArrayOf(9, 8, 7, 6)
        val frames = framing.chunk(first, 23) + framing.chunk(second, 23)
        assertArrayEquals(first, framing.accept(frames[0]))
        assertArrayEquals(second, framing.accept(frames[1]))
    }

    @Test
    fun `invalid frame resets partially assembled message`() {
        val framing = BleFraming()
        val partial = framing.chunk(ByteArray(60), 23)
        assertNull(framing.accept(partial.first()))
        // Заголовок обещает 127 байт данных, а прислано 1 — кадр битый.
        assertNull(framing.accept(byteArrayOf(0xFF.toByte(), 1)))
        val single = framing.chunk(byteArrayOf(5, 6), 23)
        assertArrayEquals(byteArrayOf(5, 6), framing.accept(single[0]))
    }

    @Test
    fun `reset drops partial message and empty frames are rejected`() {
        val framing = BleFraming()
        val partial = framing.chunk(ByteArray(60), 23)
        assertNull(framing.accept(partial.first()))
        framing.reset()
        assertNull(framing.accept(ByteArray(0)))
        val single = framing.chunk(byteArrayOf(9), 23)
        assertArrayEquals(byteArrayOf(9), framing.accept(single[0]))
    }

    @Test(expected = IllegalArgumentException::class)
    fun `mtu smaller than header rejects`() {
        BleFraming().chunk(byteArrayOf(1), 4)
    }
}
