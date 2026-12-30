package com.hive.messenger.plugin

import android.content.Context

data class PreparedPluginLaunch(
    val pluginId: String,
    val packageName: String,
    val uid: Int,
    val thirdPartyWarningRequired: Boolean,
    val launchToken: String,
)

/**
 * Подготовка запуска установленного плагина. Никакой оценки добросовестности:
 * только сверка технической личности установленного Android-пакета с реестром.
 * Сторонний сертификат требует согласия пользователя; для подписи Roy — нет.
 */
class PluginLaunchCoordinator(
    private val context: Context,
    private val registry: PluginRegistry,
    private val trustedDevelopers: TrustedDeveloperStore? = null,
) {
    fun prepareLaunch(
        pluginId: String,
        thirdPartyWarningAccepted: Boolean,
    ): PreparedPluginLaunch? {
        val record = try { registry.find(pluginId) } catch (_: Exception) { null } ?: return null
        if (record.packageName.isBlank()) return null
        val applicationInfo = try {
            context.packageManager.getApplicationInfo(record.packageName, 0)
        } catch (_: Exception) {
            return null
        }
        val resolver = PluginPackageResolver(context)
        val identity = resolver.resolve(applicationInfo.uid) ?: return null
        if (identity.packageName != record.packageName ||
            identity.certSha256 != record.signingCertSha256 ||
            identity.uid != applicationInfo.uid
        ) return null
        val hostCert = resolver.resolve(android.os.Process.myUid())?.certSha256 ?: return null
        val trusted = trustedDevelopers?.isTrusted(record.developerId, identity.certSha256) == true
        val requiresWarning = pluginRequiresRiskWarning(hostCert, identity.certSha256, trusted)
        if (requiresWarning && !thirdPartyWarningAccepted) return null
        val token = PluginHostRuntime.issueLaunchToken(
            context,
            record.pluginId,
            identity.packageName,
            identity.uid,
            identity.certSha256,
            thirdPartyWarningAccepted,
        ) ?: return null
        return PreparedPluginLaunch(
            record.pluginId,
            identity.packageName,
            identity.uid,
            requiresWarning,
            token,
        )
    }
}
