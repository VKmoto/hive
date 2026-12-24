package com.hive.messenger.diagnostics

import android.util.Log as AndroidLog

/** Пишет событие одновременно в logcat и в пользовательский журнал Roy. */
object DiagLog {
    fun d(tag: String, message: String) {
        AndroidLog.d(tag, message)
        DiagnosticsLog.add("D", tag, message)
    }

    fun i(tag: String, message: String) {
        AndroidLog.i(tag, message)
        DiagnosticsLog.add("I", tag, message)
    }

    fun w(tag: String, message: String) {
        AndroidLog.w(tag, message)
        DiagnosticsLog.add("W", tag, message)
    }

    fun e(tag: String, message: String) {
        AndroidLog.e(tag, message)
        DiagnosticsLog.add("E", tag, message)
    }
}
