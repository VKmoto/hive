package com.hive.messenger

/** DM-адрес устройства: lowercase hex X25519 public key (64 hex-символа).
 *  Не зависит от группы и её эпохи; см. spec §7. */
fun dmAddress(publicKey: ByteArray): String {
    val hex = "0123456789abcdef"
    val out = StringBuilder(publicKey.size * 2)
    for (byte in publicKey) {
        val value = byte.toInt() and 0xFF
        out.append(hex[value ushr 4])
        out.append(hex[value and 0x0F])
    }
    return out.toString()
}

/** Разбирает DM-адрес в X25519 public key; null при неверном формате. */
fun parseDmAddress(address: String): ByteArray? {
    if (address.length != 64) return null
    val bytes = ByteArray(32)
    for (i in 0 until 32) {
        val hi = Character.digit(address[i * 2], 16)
        val lo = Character.digit(address[i * 2 + 1], 16)
        if (hi < 0 || lo < 0) return null
        bytes[i] = ((hi shl 4) or lo).toByte()
    }
    return bytes
}
