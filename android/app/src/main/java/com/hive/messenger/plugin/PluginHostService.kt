package com.hive.messenger.plugin

import android.app.Service
import android.content.Intent
import android.os.Binder
import android.os.IBinder

/**
 * Экспортированная точка handshake. Никакого signature-permission нет:
 * сторонний APK с собственным сертификатом должен иметь техническую
 * возможность подключиться, но capability выдаются только по одноразовому
 * launch-токену и при совпадении UID/пакета/сертификата на каждом вызове.
 */
class PluginHostService : Service() {
    private var auth: PluginBindingAuth? = null
    private var resolver: PluginPackageResolver? = null

    private val handshake = object : IPluginHostService.Stub() {
        override fun connect(pluginId: String?, launchToken: String?): ICapabilityBroker? {
            if (pluginId.isNullOrBlank() || launchToken.isNullOrBlank()) return null
            val security = auth ?: return null
            val callerUid = Binder.getCallingUid()
            val identity = resolver ?: return null
            val sessionToken = security.authenticateLaunch(launchToken, callerUid, identity)
                ?: return null
            val principal = security.authorize(sessionToken, callerUid, identity)
                ?: return null
            if (principal.pluginId != pluginId) {
                security.revoke(sessionToken)
                return null
            }
            return CapabilityBroker(security, identity, sessionToken, principal.pluginId)
        }
    }

    override fun onCreate() {
        super.onCreate()
        auth = PluginHostRuntime.auth(this)
        resolver = PluginHostRuntime.callerResolver(this)
    }

    override fun onBind(intent: Intent?): IBinder? {
        if (intent?.action != ACTION_PLUGIN_HOST) return null
        return handshake
    }

    override fun onDestroy() {
        auth = null
        resolver = null
        super.onDestroy()
    }

    /** Binder живёт ровно для одной аутентифицированной сессии. */
    private class CapabilityBroker(
        private val security: PluginBindingAuth,
        private val identity: PluginPackageResolver,
        private val sessionToken: String,
        private val pluginId: String,
    ) : ICapabilityBroker.Stub() {
        private fun authorized(): Boolean {
            val principal = security.authorize(sessionToken, Binder.getCallingUid(), identity)
                ?: return false
            return principal.pluginId == pluginId
        }

        override fun ping(): Boolean = authorized()

        override fun getHostApiVersion(): Int {
            if (!authorized()) throw SecurityException("plugin session is not authorized")
            return PluginHostRuntime.HOST_API_VERSION
        }

        override fun getPluginId(): String {
            if (!authorized()) throw SecurityException("plugin session is not authorized")
            return pluginId
        }

        override fun disconnect() {
            if (authorized()) security.revoke(sessionToken)
        }
    }

    companion object {
        const val ACTION_PLUGIN_HOST = "com.hive.messenger.plugin.ACTION_HOST"
        const val HOST_API_VERSION = PluginHostRuntime.HOST_API_VERSION
    }
}
