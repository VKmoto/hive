package com.hive.messenger.transport

import java.util.UUID

/**
 * BLE-константы roy-профиля (спецификация v2.1, раздел 2.1).
 *
 * Roy объявляет один GATT-сервис с двумя характеристиками:
 * - RX (write): удалённый узел пишет сюда байты, локальный узел читает;
 * - TX (notify): локальный узел уведомляет удалённый узел о входящих байтах.
 *
 * UUID сгенерированы по шаблону Type 4 UUID (random), чтобы избежать
 * совпадения с существующими профилями.
 */
object RoyBleProfile {
    /** Имя сервиса — для обнаружения устройством «это Roy». */
    const val SERVICE_NAME = "RoyMesh"

    /** UUID GATT-сервиса roy. */
    val SERVICE_UUID: UUID = UUID.fromString("a1b2c3d4-0001-4000-8000-000000000001")

    /** UUID характеристики RX (write без ответа). */
    val RX_CHARACTERISTIC_UUID: UUID = UUID.fromString("a1b2c3d4-0002-4000-8000-000000000002")

    /** UUID характеристики TX (notify). */
    val TX_CHARACTERISTIC_UUID: UUID = UUID.fromString("a1b2c3d4-0003-4000-8000-000000000003")

    /**
     * Имя advertising-пакета, по которому узлы находят друг друга.
     * Формат: `roy:<service_uuid_prefix>`.
     */
    const val ADVERTISING_PREFIX = "roy:"
}