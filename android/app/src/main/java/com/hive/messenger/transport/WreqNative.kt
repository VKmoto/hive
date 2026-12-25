package com.hive.messenger.transport

/**
 * Debug-прототип JNI-интеграции wreq/BoringSSL.
 *
 * Библиотека намеренно не входит в APK: для эксперимента её кладут в
 * приватный filesDir через run-as. Штатный OkHttp/WssTransport не зависит
 * от этого объекта; вызов выполняется только по debug intent extra.
 */
object WreqNative {
    init {
        System.load("/data/user/0/com.hive.messenger/files/libc++_shared.so")
        System.load("/data/user/0/com.hive.messenger/files/libroy_wreq_jni.so")
    }

    /** Блокирующий probe; вызывать только из фонового потока. */
    external fun probe(host: String): String
}
