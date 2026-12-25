package com.hive.messenger.transport

import java.nio.ByteBuffer
import java.security.MessageDigest

/** Транспортные чанки большого уже зашифрованного сообщения Roy. */
internal object WssChunking {
    const val CHUNK_BYTES = 120_000
    const val HEADER_BYTES = 8 + 32 + 4 + 4 + 4
    const val MAX_TRANSFER_BYTES = 64 * 1024 * 1024
    private const val MAX_CHUNKS = 1000
    private val MAGIC = byteArrayOf(0x52, 0x4f, 0x59, 0x43, 0x48, 0x4e, 0x4b, 0x31)

    data class Chunk(
        val digest: ByteArray,
        val index: Int,
        val count: Int,
        val totalBytes: Int,
        val data: ByteArray,
    )

    fun digest(data: ByteArray): ByteArray =
        MessageDigest.getInstance("SHA-256").digest(data)

    fun hasMagic(frame: ByteArray): Boolean {
        if (frame.size < HEADER_BYTES) return false
        for (i in MAGIC.indices) if (frame[i] != MAGIC[i]) return false
        return true
    }

    fun chunkCount(size: Int): Int = (size + CHUNK_BYTES - 1) / CHUNK_BYTES

    fun buildChunk(data: ByteArray, digest: ByteArray, index: Int): ByteArray {
        val count = chunkCount(data.size)
        require(digest.size == 32 && index in 0 until count)
        val offset = index * CHUNK_BYTES
        val length = minOf(CHUNK_BYTES, data.size - offset)
        return ByteBuffer.allocate(HEADER_BYTES + length)
            .put(MAGIC)
            .put(digest)
            .putInt(index)
            .putInt(count)
            .putInt(data.size)
            .put(data, offset, length)
            .array()
    }

    fun parseChunk(frame: ByteArray): Chunk? {
        if (!hasMagic(frame)) return null
        val header = ByteBuffer.wrap(frame, MAGIC.size, HEADER_BYTES - MAGIC.size)
        val digest = ByteArray(32).also { header.get(it) }
        val index = header.int
        val count = header.int
        val totalBytes = header.int
        if (count !in 1..MAX_CHUNKS || totalBytes !in 1..MAX_TRANSFER_BYTES ||
            count != chunkCount(totalBytes) || index !in 0 until count
        ) return null
        val offset = index * CHUNK_BYTES
        val expected = minOf(CHUNK_BYTES, totalBytes - offset)
        if (frame.size != HEADER_BYTES + expected) return null
        return Chunk(
            digest = digest,
            index = index,
            count = count,
            totalBytes = totalBytes,
            data = frame.copyOfRange(HEADER_BYTES, frame.size),
        )
    }
}

/**
 * Собирает части в памяти в пределах timeout. Обычные (не chunked)
 * сообщения возвращаются как есть. Неполный или повреждённый transfer
 * никогда не попадает в decrypt/ACK.
 */
internal class WssChunkAssembler(
    private val timeoutMs: Long = 180_000,
    private val now: () -> Long = { System.currentTimeMillis() },
) {
    private class Pending(
        val digest: ByteArray,
        val count: Int,
        val totalBytes: Int,
        val parts: Array<ByteArray?>,
        var received: Int,
        var updatedAt: Long,
    )

    private val transfers = LinkedHashMap<String, Pending>()

    @Synchronized
    fun accept(frame: ByteArray): ByteArray? {
        if (!WssChunking.hasMagic(frame)) return frame
        val chunk = WssChunking.parseChunk(frame) ?: return null
        val current = now()
        val stale = transfers.entries.filter { current - it.value.updatedAt > timeoutMs }
        stale.forEach { transfers.remove(it.key) }
        val key = chunk.digest.joinToString("") { "%02x".format(it) }
        var pending = transfers[key]
        if (pending == null) {
            pending = Pending(
                digest = chunk.digest,
                count = chunk.count,
                totalBytes = chunk.totalBytes,
                parts = arrayOfNulls(chunk.count),
                received = 0,
                updatedAt = current,
            )
            transfers[key] = pending
        } else if (pending.count != chunk.count || pending.totalBytes != chunk.totalBytes) {
            return null
        }
        if (pending.parts[chunk.index] == null) {
            pending.parts[chunk.index] = chunk.data
            pending.received += 1
        }
        pending.updatedAt = current
        if (pending.received != pending.count) return null
        transfers.remove(key)
        val joined = ByteArray(pending.totalBytes)
        var offset = 0
        for (part in pending.parts) {
            val bytes = part ?: return null
            bytes.copyInto(joined, offset)
            offset += bytes.size
        }
        if (offset != pending.totalBytes) return null
        val digest = WssChunking.digest(joined)
        return if (MessageDigest.isEqual(digest, pending.digest)) joined else null
    }
}
