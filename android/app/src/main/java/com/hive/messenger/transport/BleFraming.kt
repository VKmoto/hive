package com.hive.messenger.transport

/**
 * Фрейминг сообщений поверх BLE (спецификация v2.1, раздел 2.1).
 *
 * BLE-запись ограничена MTU (по умолчанию 23 байта, до ~517 после
 * обновления). Сериализованное [`Message`] может быть больше, поэтому
 * транспорт режет байты на кадры. Формат кадра:
 *
 * - каждый кадр: 1 байт заголовок + до 127 байт данных;
 * - заголовок: бит 7 = «есть продолжение» (1), биты 0–6 = длина данных
 *   в этом кадре (0–127);
 * - приёмник накапливает данные кадров до кадра без бита продолжения и
 *   возвращает накопленный блок как есть; контроль целостности (в т.ч.
 *   u16-длина в wire-формате roy) — ответственность протокола roy
 *   ([`com.hive.messenger.core.decodeMessage`]), а не кадрирования.
 *
 * Класс не имеет Android-зависимостей и тестируемая логика отдельно от
 * GATT-обвязки.
 */
class BleFraming {
    companion object {
        /** Максимум данных в одном кадре (7 бит заголовка). */
        const val MAX_CHUNK = 127

        /** байт заголовка: «есть продолжение». */
        private const val CONTINUATION_BIT = 0x80
    }

    /** Буфер накопленных байт текущего сообщения. */
    private val buffer = ArrayList<Byte>()

    /**
     * Кадрирует блок байт под MTU.
     *
     * @param payload произвольный блок байт (например, wire-формат roy).
     * @param mtu максимальный размер ATT-записи (включая 3 байта overhead).
     * @return список кадров, каждый — заголовок + данные.
     */
    fun chunk(payload: ByteArray, mtu: Int): List<ByteArray> {
        // Полезная capacity кадра: MTU минус ATT-overhead (3 байта) минус
        // байт заголовка кадра.
        val capacity = (mtu - 3 - 1).coerceAtMost(MAX_CHUNK)
        require(capacity > 0) { "mtu too small: $mtu" }

        val frames = ArrayList<ByteArray>()
        var offset = 0
        while (offset < payload.size) {
            val end = (offset + capacity).coerceAtMost(payload.size)
            val chunkLen = end - offset
            val hasMore = end < payload.size
            val header =
                if (hasMore) (CONTINUATION_BIT or chunkLen).toByte() else chunkLen.toByte()
            val frame = ByteArray(1 + chunkLen)
            frame[0] = header
            payload.copyInto(frame, destinationOffset = 1, startIndex = offset, endIndex = end)
            frames.add(frame)
            offset = end
        }
        return frames
    }

    /**
     * Добавляет полученный кадр в буфер. Возвращает накопленный блок,
     * когда кадр без бита продолжения закрывает сообщение; иначе null
     * (продолжаем копить).
     */
    fun accept(frame: ByteArray): ByteArray? {
        if (frame.isEmpty()) return null
        val header = frame[0].toInt() and 0xFF
        val hasMore = header and CONTINUATION_BIT != 0
        val chunkLen = header and 0x7F
        if (chunkLen != frame.size - 1) {
            // Заголовок не соответствует размеру кадра — сброс.
            buffer.clear()
            return null
        }
        for (i in 1 until frame.size) {
            buffer.add(frame[i])
        }
        if (hasMore) return null

        // Кадры собраны: возвращаем блок целиком (целостность проверит roy-протокол).
        val message = ByteArray(buffer.size)
        for (i in buffer.indices) {
            message[i] = buffer[i]
        }
        buffer.clear()
        return message
    }

    /** Сбрасывает накопленный буфер (например, при разрыве соединения). */
    fun reset() {
        buffer.clear()
    }
}
