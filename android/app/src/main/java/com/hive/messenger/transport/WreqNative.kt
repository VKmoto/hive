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
}
