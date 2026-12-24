package com.hive.messenger.diagnostics

import android.content.Context
import java.io.File
import java.text.SimpleDateFormat
import java.util.ArrayDeque
import java.util.Date
import java.util.Locale

/**
 * Небольшой локальный журнал для пользовательской диагностики mesh.
 *
 * Хранит последние события в памяти и дублирует их в приватный файл
 * приложения, чтобы журнал пережил падение/перезапуск. В журнал попадают
 * только технические события: этапы транспорта, статусы и ошибки. Ключи,
 * пароли, открытый текст сообщений и payload сюда не передаются.
 */
object DiagnosticsLog {
    private const val MAX_LINES = 800
    private const val MAX_FILE_BYTES = 256 * 1024L
    private const val FILE_NAME = "roy-diagnostics.log"

    private val entries = ArrayDeque<String>()
    private val timeFormat = SimpleDateFormat("HH:mm:ss.SSS", Locale.US)
    private val macPattern = Regex("(?i)\\b(?:[0-9a-f]{2}:){5}[0-9a-f]{2}\\b")
    private var file: File? = null

    @Synchronized
    fun initialize(context: Context) {
        if (file != null) return
        val target = File(context.applicationContext.filesDir, FILE_NAME)
        file = target
        try {
            if (target.exists()) {
                target.readLines().takeLast(MAX_LINES).forEach { entries.addLast(it) }
            }
        } catch (_: Exception) {
            // Повреждённый файл не должен мешать запуску приложения.
        }
        add("I", "Diagnostics", "journal started")
    }

    @Synchronized
    fun add(level: String, tag: String, message: String) {
        val clean = message.replace('\n', ' ').replace('\r', ' ').take(1200)
        val line = "${timeFormat.format(Date())} $level/$tag: ${sanitize(clean)}"
        entries.addLast(line)
        while (entries.size > MAX_LINES) entries.removeFirst()
        val target = file ?: return
        try {
            if (target.length() + line.length > MAX_FILE_BYTES) rewrite(target)
            target.appendText(line + "\n")
        } catch (_: Exception) {
            // Файл недоступен: журнал остаётся в памяти до конца сессии.
        }
    }

    @Synchronized
    fun snapshot(): String = entries.joinToString("\n")

    @Synchronized
    fun clear() {
        entries.clear()
        try {
            file?.writeText("")
        } catch (_: Exception) {
            // Следующие записи попробуют снова.
        }
    }

    private fun rewrite(target: File) {
        target.writeText(entries.joinToString("\n", postfix = "\n"))
    }

    private fun sanitize(value: String): String = macPattern.replace(value, "<mac>")
}
