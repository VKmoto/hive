package com.hive.messenger.ui.chat

import java.nio.ByteBuffer
import java.nio.charset.StandardCharsets

/** Photo bytes plus optional caption; legacy photo messages are raw bytes. */
data class PhotoPayload(
    val image: ByteArray,
    val caption: String,
)

private val CAPTION_MAGIC = byteArrayOf(
    0x52, 0x4f, 0x59, 0x50, 0x48, 0x4f, 0x54, 0x4f, 0x01,
)
private const val MAX_CAPTION_BYTES = 4096

fun packPhotoPayload(image: ByteArray, caption: String): ByteArray {
    val captionBytes = caption.toByteArray(StandardCharsets.UTF_8)
    require(captionBytes.size <= MAX_CAPTION_BYTES) { "photo caption too long" }
    return ByteBuffer.allocate(CAPTION_MAGIC.size + 4 + captionBytes.size + image.size)
        .put(CAPTION_MAGIC)
        .putInt(captionBytes.size)
        .put(captionBytes)
        .put(image)
        .array()
}

fun unpackPhotoPayload(payload: ByteArray): PhotoPayload {
    if (payload.size < CAPTION_MAGIC.size + 4) return PhotoPayload(ByteArray(0), "")
    for (index in CAPTION_MAGIC.indices) {
        if (payload[index] != CAPTION_MAGIC[index]) return PhotoPayload(ByteArray(0), "")
    }
    val captionLength = ByteBuffer.wrap(payload, CAPTION_MAGIC.size, 4).int
    val start = CAPTION_MAGIC.size + 4
    if (captionLength <= 0 || captionLength > MAX_CAPTION_BYTES ||
        start + captionLength > payload.size
    ) {
        return PhotoPayload(ByteArray(0), "")
    }
    val caption = String(payload, start, captionLength, StandardCharsets.UTF_8)
    return PhotoPayload(payload.copyOfRange(start + captionLength, payload.size), caption)
}
