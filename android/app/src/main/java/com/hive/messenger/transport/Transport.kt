package com.hive.messenger.transport

/**
 * Абстракция транспорта для mesh-сообщений (спецификация v2.1, раздел 2.1).
 *
 * Реализации: BLE (Bluetooth Low Energy), Wi-Fi Direct, интернет-релей.
 * Каждая реализация инкапсулирует детали протокола и предоставляет
 * единый интерфейс для отправки/получения сообщений.
 */
interface Transport {
    /**
     * Идентификатор транспорта (для логирования и отладки).
     */
    val id: String

    /**
     * Запускает транспорт (подключение, сканирование, и т.д.).
     *
     * @param onSuccess Вызывается при успешном запуске.
     * @param onError Вызывается при ошибке запуска.
     */
    fun start(onSuccess: () -> Unit, onError: (Exception) -> Unit)

    /**
     * Останавливает транспорт (отключение, освобождение ресурсов).
     */
    fun stop()

    /**
     * Отправляет сырые байты через транспорт.
     *
     * @param data Байты для отправки (уже сериализованное сообщение).
     * @param onSuccess Вызывается при успешной отправке.
     * @param onError Вызывается при ошибке отправки.
     */
    fun send(data: ByteArray, onSuccess: () -> Unit, onError: (Exception) -> Unit)

    /**
     * Устанавливает обработчик входящих сообщений.
     *
     * @param handler Вызывается при получении байтов от удалённого узла.
     */
    fun setOnMessageReceived(handler: (ByteArray) -> Unit)

    /** WSS only: relay подтвердил durable mailbox для последнего publish. */
    fun setOnPublishAcknowledged(handler: ((ByteArray, Boolean) -> Unit)?) {}

    /**
     * Проверяет, запущен ли транспорт.
     */
    fun isRunning(): Boolean
}
