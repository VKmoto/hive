package com.hive.messenger.transport

/** Глобальный выбор политики исходящих сообщений. */
enum class TransportMode {
    /** Текущее поведение: доступный mesh имеет приоритет, затем WSS. */
    AUTO,
    /** BLE/Wi-Fi Direct; интернет-маршрут запрещён для новых отправок. */
    MESH,
    /** Только живая аутентифицированная WSS-сессия; mesh не используется. */
    INTERNET,
}

/** Реальная доступность транспортов в момент последнего опроса. */
data class TransportStatus(
    val meshAvailable: Boolean,
    val internetAvailable: Boolean,
) {
    val anyAvailable: Boolean
        get() = meshAvailable || internetAvailable
}
