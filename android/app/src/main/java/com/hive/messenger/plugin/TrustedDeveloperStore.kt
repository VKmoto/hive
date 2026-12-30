package com.hive.messenger.plugin

import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject

/** Локальный список доверия ПОЛЬЗОВАТЕЛЯ (не глобальный allowlist Roy).
 *  Доверие привязано к developer_id + сертификату; смена ключа требует нового
 *  согласия. Добавление возможно только явным действием в UI Roy. */
class TrustedDeveloperStore(private val preferences: SharedPreferences) {
    private val lock = Any()
    private val key = "plugin_trusted_developers_v1"

    fun isTrusted(developerId: String, certSha256: String): Boolean = synchronized(lock) {
        readAll().any {
            it.developerId == developerId && it.certSha256 == certSha256.lowercase()
        }
    }

    fun trust(developerId: String, certSha256: String): Boolean {
        if (developerId.isBlank() || certSha256.length != 64) return false
        synchronized(lock) {
            val all = readAll()
            val normalized = certSha256.lowercase()
            if (all.any { it.developerId == developerId && it.certSha256 == normalized }) return true
            writeAll(all + Entry(developerId, normalized))
        }
        return true
    }

    fun revoke(developerId: String, certSha256: String): Boolean = synchronized(lock) {
        val all = readAll()
        val normalized = certSha256.lowercase()
        val kept = all.filterNot {
            it.developerId == developerId && it.certSha256 == normalized
        }
        if (kept.size == all.size) return@synchronized false
        writeAll(kept)
        true
    }

    private data class Entry(val developerId: String, val certSha256: String)

    private fun readAll(): List<Entry> {
        val raw = preferences.getString(key, null) ?: return emptyList()
        return try {
            val array = JSONArray(raw)
            buildList {
                for (i in 0 until array.length()) {
                    val item = array.getJSONObject(i)
                    add(Entry(item.getString("developer_id"), item.getString("cert_sha256")))
                }
            }
        } catch (_: Exception) {
            emptyList()
        }
    }

    private fun writeAll(entries: List<Entry>) {
        val array = JSONArray()
        for (entry in entries) {
            array.put(
                JSONObject()
                    .put("developer_id", entry.developerId)
                    .put("cert_sha256", entry.certSha256)
            )
        }
        preferences.edit().putString(key, array.toString()).commit()
    }
}
