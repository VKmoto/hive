package com.hive.messenger.plugin

import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject

private data class PluginGrantRecord(
    val pluginId: String,
    val certSha256: String,
    val capabilities: List<String>,
)

/**
 * Явные пользовательские grant'ы, привязанные к pluginId и сертификату.
 * Смена сертификата сбрасывает старые разрешения. Новая capability, которой
 * не было в выданном наборе, не становится активной автоматически.
 */
class PluginGrantStore(private val preferences: SharedPreferences) {
    private val lock = Any()
    private val key = "plugin_user_grants_v1"

    fun effectiveGrants(
        pluginId: String,
        certSha256: String,
        declared: Collection<String>,
    ): Set<String> = synchronized(lock) {
        val record = readAll().firstOrNull {
            it.pluginId == pluginId && it.certSha256 == certSha256.lowercase()
        } ?: return@synchronized emptySet()
        PluginCapabilityPolicy.effective(declared, record.capabilities)
    }

    /** Вызывать только после явного согласия пользователя на показанные caps. */
    fun grant(
        pluginId: String,
        certSha256: String,
        approvedCapabilities: Collection<String>,
    ): Set<String> = synchronized(lock) {
        val all = readAll().filterNot { it.pluginId == pluginId }
        val record = PluginGrantRecord(
            pluginId,
            certSha256.lowercase(),
            PluginCapabilityPolicy.sanitizeUserGrant(approvedCapabilities).sorted(),
        )
        writeAll(all + record)
        record.capabilities.toSet()
    }

    fun revoke(pluginId: String): Boolean = synchronized(lock) {
        val all = readAll()
        val kept = all.filterNot { it.pluginId == pluginId }
        if (kept.size == all.size) return@synchronized false
        writeAll(kept)
        true
    }

    private fun readAll(): List<PluginGrantRecord> {
        val raw = preferences.getString(key, null) ?: return emptyList()
        return try {
            val array = JSONArray(raw)
            buildList {
                for (index in 0 until array.length()) {
                    val item = array.getJSONObject(index)
                    val caps = item.getJSONArray("capabilities")
                    add(
                        PluginGrantRecord(
                            item.getString("plugin_id"),
                            item.getString("cert_sha256"),
                            buildList {
                                for (i in 0 until caps.length()) add(caps.getString(i))
                            },
                        )
                    )
                }
            }
        } catch (error: Exception) {
            throw PluginRegistryException(error.message ?: "corrupted plugin grants")
        }
    }

    private fun writeAll(records: List<PluginGrantRecord>) {
        val array = JSONArray()
        for (record in records) {
            array.put(
                JSONObject()
                    .put("plugin_id", record.pluginId)
                    .put("cert_sha256", record.certSha256)
                    .put("capabilities", JSONArray(record.capabilities))
            )
        }
        if (!preferences.edit().putString(key, array.toString()).commit()) {
            throw PluginRegistryException("failed to persist plugin grants")
        }
    }
}
