package com.hive.messenger.transport

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Test

class WssChunkingTest {
    @Test
    fun chunked_message_reassembles_out_of_order_and_ignores_duplicates() {
        val data = ByteArray(WssChunking.CHUNK_BYTES * 2 + 137) { (it * 31).toByte() }
        val digest = WssChunking.digest(data)
        val count = WssChunking.chunkCount(data.size)
        val chunks = (0 until count).map { WssChunking.buildChunk(data, digest, it) }
        val assembler = WssChunkAssembler()
        var now = 1000L
        assertNull(assembler.accept(chunks[2]))
        assertNull(assembler.accept(chunks[0]))
        assertNull(assembler.accept(chunks[2]))
        val result = assembler.accept(chunks[1])
        assertArrayEquals(data, result)
    }

    @Test
    fun regular_message_returns_unchanged() {
        val data = byteArrayOf(1, 2, 3, 4, 5)
        assertSame(data, WssChunkAssembler().accept(data))
    }

    @Test
    fun tampered_chunk_is_rejected_by_sha256() {
        val data = ByteArray(WssChunking.CHUNK_BYTES + 10) { it.toByte() }
        val digest = WssChunking.digest(data)
        val first = WssChunking.buildChunk(data, digest, 0)
        val second = WssChunking.buildChunk(data, digest, 1)
        first[WssChunking.HEADER_BYTES] = (first[WssChunking.HEADER_BYTES].toInt() xor 1).toByte()
        val assembler = WssChunkAssembler()
        assertNull(assembler.accept(first))
        assertNull(assembler.accept(second))
    }
}
