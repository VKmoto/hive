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

/** Чистый снимок маршрутной доступности после применения политики. */
data class EffectiveTransportAvailability(
    val ble: Boolean,
    val wifiDirect: Boolean,
    val internetWss: Boolean,
)

/**
 * Применяет ручную политику к реальной доступности. Выбранный mesh никогда
 * не использует WSS; выбранный internet никогда не использует BLE/Wi-Fi.
 */
fun TransportMode.effectiveAvailability(
    ble: Boolean,
    wifiDirect: Boolean,
    internetWss: Boolean,
): EffectiveTransportAvailability = when (this) {
    TransportMode.AUTO -> EffectiveTransportAvailability(ble, wifiDirect, internetWss)
    TransportMode.MESH -> EffectiveTransportAvailability(ble, wifiDirect, false)
    TransportMode.INTERNET -> EffectiveTransportAvailability(false, false, internetWss)
}

/** Реальная доступность транспортов в момент последнего опроса. */
data class TransportStatus(
    val meshAvailable: Boolean,
    val internetAvailable: Boolean,
) {
    val anyAvailable: Boolean
        get() = meshAvailable || internetAvailable
}
