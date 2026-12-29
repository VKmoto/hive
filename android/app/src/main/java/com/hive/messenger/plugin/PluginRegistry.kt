package com.hive.messenger.plugin

import android.content.SharedPreferences
import com.hive.messenger.core.PluginManifest
import com.hive.messenger.core.PluginTrustDecision
import com.hive.messenger.core.checkPluginManifestCompatible
import com.hive.messenger.core.evaluatePluginSigning
import com.hive.messenger.core.parsePluginManifest
import org.json.JSONArray
import org.json.JSONObject

/** Запись установленного плагина. Подписанный сертификат не перезаписывается
 *  без явного согласия пользователя (TOFU/pinning §17.5). */
data class InstalledPlugin(
    val pluginId: String,
    val name: String,
    val version: String,
    val minHostVersion: String,
    val hostApiVersion: Long,
    val developerId: String,
    val repoUrl: String,
    val signingCertSha256: String,
    val apkPath: String,
    val manifestJson: String,
    val installedAtMs: Long,
    val packageName: String = "",
    val appUid: Int = -1,
)

data class PluginRegistration(
    val accepted: Boolean,
    val decision: PluginTrustDecision,
    val plugin: InstalledPlugin?,
)

class PluginRegistryException(message: String) : Exception(message)

/**
 * Персистентный реестр проверенных plugin-паспортов и привязок сертификата.
 * Установку APK и вычисление фактического SHA-256 сертификата выполняет
 * Android-хост через PackageManager; реестр только применяет политику и
 * сохраняет результат. Скрытых доверительных решений по умолчанию нет.
 */
class PluginRegistry(
    private val preferences: SharedPreferences,
    private val hostVersion: String = "2.9.0",
) {
    private val lock = Any()
    private val key = "installed_plugins_v1"

    fun installed(): List<InstalledPlugin> = synchronized(lock) { readAll() }

    fun find(pluginId: String): InstalledPlugin? =
        installed().firstOrNull { it.pluginId == pluginId }

    fun pinnedCertificate(pluginId: String): String? = find(pluginId)?.signingCertSha256

    /** Разбор строгого plugin.json; неизвестные поля и опасные capability
     *  отклоняются в Rust-ядре. */
    fun parseManifest(manifestJson: String): PluginManifest =
        try {
            parsePluginManifest(manifestJson)
        } catch (error: Exception) {
            throw PluginRegistryException(error.message ?: "invalid plugin manifest")
        }

    /**
     * Новую установку можно сохранить только с confirmed=true для первого
     * контакта. Смену ключа разработчика разрешает только отдельное
     * allowKeyChange=true (результат явного диалога), иначе запись остаётся
     * прежней и возвращается accepted=false.
     */
    fun verifyAndRegister(
        manifestJson: String,
        apkPath: String,
        actualCertSha256: String,
        hostCertSha256: String?,
        confirmedFirstUse: Boolean,
        allowKeyChange: Boolean,
        nowMs: Long = System.currentTimeMillis(),
        supportedHostApi: UInt = 1u,
        packageName: String = "",
        appUid: Int = -1,
    ): PluginRegistration = synchronized(lock) {
        val manifest = parseManifest(manifestJson)
        try {
            checkPluginManifestCompatible(manifest, hostVersion, supportedHostApi)
        } catch (error: Exception) {
            throw PluginRegistryException(error.message ?: "incompatible plugin")
        }
        val all = readAll()
        val existing = all.firstOrNull { it.pluginId == manifest.pluginId }
        val decision = try {
            evaluatePluginSigning(
                manifest.signingCertSha256,
                actualCertSha256,
                existing?.signingCertSha256,
                hostCertSha256,
                allowKeyChange,
            )
        } catch (error: Exception) {
            throw PluginRegistryException(error.message ?: "invalid certificate")
        }
        val accepted = when (decision) {
            PluginTrustDecision.HOST_OWNED,
            PluginTrustDecision.PINNED -> true
            PluginTrustDecision.TRUST_ON_FIRST_USE -> confirmedFirstUse
            PluginTrustDecision.KEY_CHANGED_APPROVED -> allowKeyChange
            PluginTrustDecision.KEY_CHANGED_BLOCKED -> false
            else -> false
        }
        if (!accepted) return@synchronized PluginRegistration(false, decision, existing)
        val record = InstalledPlugin(
            pluginId = manifest.pluginId,
            name = manifest.name,
            version = manifest.version,
            minHostVersion = manifest.minHostVersion,
            hostApiVersion = manifest.hostApiVersion.toLong(),
            developerId = manifest.developerId,
            repoUrl = manifest.repoUrl,
            signingCertSha256 = actualCertSha256.lowercase(),
            apkPath = apkPath,
            manifestJson = manifestJson,
            installedAtMs = nowMs,
            packageName = packageName,
            appUid = appUid,
        )
        val updated = all.filterNot { it.pluginId == record.pluginId } + record
        writeAll(updated)
        PluginRegistration(true, decision, record)
    }

    fun remove(pluginId: String): Boolean = synchronized(lock) {
        val all = readAll()
        val updated = all.filterNot { it.pluginId == pluginId }
        if (updated.size == all.size) return@synchronized false
        writeAll(updated)
        true
    }

    private fun readAll(): List<InstalledPlugin> {
        val raw = preferences.getString(key, null) ?: return emptyList()
        return try {
            val array = JSONArray(raw)
            buildList {
                for (index in 0 until array.length()) {
                    val item = array.getJSONObject(index)
                    add(
                        InstalledPlugin(
                            pluginId = item.getString("plugin_id"),
                            name = item.getString("name"),
                            version = item.getString("version"),
                            minHostVersion = item.getString("min_host_version"),
                            hostApiVersion = item.getLong("host_api_version"),
                            developerId = item.getString("developer_id"),
                            repoUrl = item.getString("repo_url"),
                            signingCertSha256 = item.getString("signing_cert_sha256"),
                            apkPath = item.getString("apk_path"),
                            manifestJson = item.getString("manifest_json"),
                            installedAtMs = item.getLong("installed_at_ms"),
                            packageName = item.optString("package_name", ""),
                            appUid = item.optInt("app_uid", -1),
                        )
                    )
                }
            }
        } catch (error: Exception) {
            throw PluginRegistryException(error.message ?: "corrupted plugin registry")
        }
    }

    private fun writeAll(items: List<InstalledPlugin>) {
        val array = JSONArray()
        for (item in items) {
            array.put(
                JSONObject()
                    .put("plugin_id", item.pluginId)
                    .put("name", item.name)
                    .put("version", item.version)
                    .put("min_host_version", item.minHostVersion)
                    .put("host_api_version", item.hostApiVersion)
                    .put("developer_id", item.developerId)
                    .put("repo_url", item.repoUrl)
                    .put("signing_cert_sha256", item.signingCertSha256)
                    .put("apk_path", item.apkPath)
                    .put("manifest_json", item.manifestJson)
                    .put("installed_at_ms", item.installedAtMs)
                    .put("package_name", item.packageName)
                    .put("app_uid", item.appUid)
            )
        }
        if (!preferences.edit().putString(key, array.toString()).commit()) {
            throw PluginRegistryException("failed to persist plugin registry")
        }
    }
}
