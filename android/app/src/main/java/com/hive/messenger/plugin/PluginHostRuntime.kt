package com.hive.messenger.plugin

import android.content.Context

/**
 * Процессные (не персистентные) состояние и токены plugin-хоста. Секреты
 * существуют только в памяти и теряются при смерти процесса/перезапуске.
 */
object PluginHostRuntime {
    const val HOST_API_VERSION = 1

    @Volatile
    private var bindingAuth: PluginBindingAuth? = null

    @Volatile
    private var resolver: PluginPackageResolver? = null

    fun auth(context: Context): PluginBindingAuth {
        bindingAuth?.let { return it }
        return synchronized(this) {
            bindingAuth ?: PluginBindingAuth().also { bindingAuth = it }
        }
    }

    fun callerResolver(context: Context): PluginPackageResolver {
        resolver?.let { return it }
        return synchronized(this) {
            resolver ?: PluginPackageResolver(context.applicationContext).also {
                resolver = it
            }
        }
    }

    /**
     * Для стороннего сертификата требует thirdPartyWarningAccepted=true
     * (пользователь видел предупреждение и выбрал «Запустить»). Плагин с
     * сертификатом, совпадающим с сертификатом Roy, — собственный/системный:
     * предупреждение и TOFU ему не нужны. Функция не проверяет добросовестность.
     */
    fun issueLaunchToken(
        context: Context,
        pluginId: String,
        packageName: String,
        uid: Int,
        pinnedCertSha256: String,
        thirdPartyWarningAccepted: Boolean,
    ): String? {
        val hostCert = callerResolver(context)
            .resolve(android.os.Process.myUid())?.certSha256
            ?: return null
        if (pluginRequiresRiskWarning(hostCert, pinnedCertSha256) &&
            !thirdPartyWarningAccepted
        ) return null
        return auth(context).issueOneTimeToken(
            pluginId,
            packageName,
            uid,
            pinnedCertSha256,
        )
    }
}
