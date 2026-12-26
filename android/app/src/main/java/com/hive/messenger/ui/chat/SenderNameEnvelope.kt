package com.hive.messenger.ui.chat

/**
 * Имя отправителя живёт только внутри AEAD-payload сообщения.
 * Наружу передаются лишь уже зашифрованные байты этого конверта.
 */
internal object SenderNameEnvelope {
    private val magic = byteArrayOf(
        'R'.code.toByte(), 'O'.code.toByte(), 'Y'.code.toByte(), 'N'.code.toByte(),
        'A'.code.toByte(), 'M'.code.toByte(), 'E'.code.toByte(), '1'.code.toByte(),
    )
    private const val maxNameBytes = 64

    fun wrap(payload: ByteArray, displayName: String): ByteArray {
        val name = displayName.trim().toByteArray(Charsets.UTF_8)
        if (name.isEmpty() || name.size > maxNameBytes) return payload
        return ByteArray(magic.size + 2 + name.size + payload.size).also { out ->
            magic.copyInto(out, 0)
            out[8] = (name.size and 0xff).toByte()
            out[9] = ((name.size ushr 8) and 0xff).toByte()
            name.copyInto(out, 10)
            payload.copyInto(out, 10 + name.size)
        }
    }

    fun unwrap(payload: ByteArray): Pair<String?, ByteArray> {
        if (payload.size < 10 || !payload.copyOfRange(0, 8).contentEquals(magic)) {
            return null to payload
        }
        val length = (payload[8].toInt() and 0xff) or ((payload[9].toInt() and 0xff) shl 8)
        if (length <= 0 || length > maxNameBytes || payload.size < 10 + length) {
            return null to payload
        }
        val name = payload.copyOfRange(10, 10 + length).toString(Charsets.UTF_8).trim()
        if (name.isEmpty()) return null to payload
        return name to payload.copyOfRange(10 + length, payload.size)
    }
}
