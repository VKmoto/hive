package com.hive.messenger.transport

/**
 * Debug-прототип JNI-интеграции wreq/BoringSSL.
 *
 * Библиотека упаковывается в debug APK как jniLibs arm64. Штатный
 * OkHttp/WssTransport не зависит от этого объекта; вызов выполняется только
 * по debug intent extra.
 */
object WreqNative {
    init {
        System.loadLibrary("c++_shared")
        System.loadLibrary("roy_wreq_jni")
    }

    /** Блокирующий probe; вызывать только из фонового потока. */
    external fun probe(host: String): String

    /** Блокирующее измерение TLS-отпечатка; только фоновый поток. */
    external fun fingerprint(): String

    /** Потоковый wreq WebSocket; handle=0 — ошибка. */
    external fun openSocket(url: String): Long

    /** Ждёт событие / timeout. Формат: [type,payload]; 0 — поток закрыт. */
    external fun poll(handle: Long, timeoutMs: Int): ByteArray?

    external fun sendText(handle: Long, text: String): Boolean

    external fun sendBinary(handle: Long, data: ByteArray): Boolean

    external fun closeSocket(handle: Long)
}
