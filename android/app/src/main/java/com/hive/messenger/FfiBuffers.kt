package com.hive.messenger

import java.nio.ByteBuffer

/**
 * UniFFI-конвертер `&[u8]` требует direct ByteBuffer. Обычный
 * `ByteBuffer.wrap(array)` — heap buffer, из-за которого Kotlin-биндинги
 * падают с IllegalArgumentException ещё до первого экрана. Каждый вызов
 * создаёт собственный direct buffer и копирует байты, не удерживая массив.
 */
fun directByteBuffer(bytes: ByteArray): ByteBuffer {
    val buffer = ByteBuffer.allocateDirect(bytes.size)
    buffer.put(bytes)
    buffer.flip()
    return buffer
}
