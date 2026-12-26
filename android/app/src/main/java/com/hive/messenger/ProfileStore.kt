package com.hive.messenger

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue

/**
 * Локальные отображаемые имена. Это метки, а не идентификаторы:
 * групповой участник по-прежнему адресуется ключом, DM — X25519-адресом.
 */
class ProfileStore(context: Context) {
    // TODO(SD-5): локальные имена at-rest сейчас не зашифрованы.
    // Сетевой конверт уже шифрует имя; локальную миграцию на Keystore сделать
    // отдельной задачей по SECURITY_DEBT.md.
    private val prefs = context.getSharedPreferences("roy_profile", Context.MODE_PRIVATE)
    var revision by mutableStateOf(0)
        private set

    private fun normalize(name: String): String? {
        val trimmed = name.trim()
        return trimmed.takeIf { it.isNotEmpty() && it.toByteArray(Charsets.UTF_8).size <= 64 }
    }

    fun ownName(): String {
        revision
        return prefs.getString("own_name", "").orEmpty()
    }

    fun saveOwnName(name: String): Boolean {
        val normalized = normalize(name) ?: return false
        prefs.edit().putString("own_name", normalized).apply()
        revision += 1
        return true
    }

    fun groupPeerName(chatId: String, peerId: String): String? {
        revision
        return prefs.getString("group:$chatId:$peerId", null)
    }

    fun dmPeerName(dmAddress: String): String? {
        revision
        return prefs.getString("dm:$dmAddress", null)
    }

    fun savePeerName(chatId: String?, peerId: String?, dmAddress: String?, name: String) {
        val normalized = normalize(name) ?: return
        val editor = prefs.edit()
        if (chatId != null && peerId != null) {
            editor.putString("group:$chatId:$peerId", normalized)
        }
        if (!dmAddress.isNullOrBlank()) editor.putString("dm:$dmAddress", normalized)
        editor.apply()
        revision += 1
    }
}
