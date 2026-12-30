package com.hive.messenger.plugin

import android.app.Service
import android.content.Context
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
    private var registry: PluginRegistry? = null
    private var grants: PluginGrantStore? = null

    private val handshake = object : IPluginHostService.Stub() {
        override fun connect(
            pluginId: String?,
            launchToken: String?,
            callback: IPluginService?,
        ): ICapabilityBroker? {
            if (pluginId.isNullOrBlank() || launchToken.isNullOrBlank() || callback == null) return null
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
            val installed = try {
                registry?.find(pluginId)
            } catch (_: Exception) {
                null
            } ?: run {
                security.revoke(sessionToken)
                return null
            }
            if (installed.signingCertSha256 != principal.certSha256) {
                security.revoke(sessionToken)
                return null
            }
            val declared = try {
                parseInstalledCapabilities(installed.manifestJson)
            } catch (_: Exception) {
                emptySet()
            }
            val broker = CapabilityBroker(
                security,
                identity,
                sessionToken,
                principal.pluginId,
                principal.certSha256,
                declared,
                grants,
            )
            val registered = PluginHostRuntime.registerConnection(
                pluginId,
                sessionToken,
                callback,
            ) {
                grants?.effectiveGrants(pluginId, principal.certSha256, declared).orEmpty()
            }
            if (!registered) {
                security.revoke(sessionToken)
                return null
            }
            return broker
        }
    }

    override fun onCreate() {
        super.onCreate()
        auth = PluginHostRuntime.auth(this)
        resolver = PluginHostRuntime.callerResolver(this)
        val preferences = getSharedPreferences("roy_preferences", Context.MODE_PRIVATE)
        registry = PluginRegistry(preferences)
        grants = PluginGrantStore(preferences)
    }

    override fun onBind(intent: Intent?): IBinder? {
        if (intent?.action != ACTION_PLUGIN_HOST) return null
        return handshake
    }

    override fun onDestroy() {
        PluginHostRuntime.clearConnections()
        auth = null
        resolver = null
        registry = null
        grants = null
        super.onDestroy()
    }

    /** Binder живёт ровно для одной аутентифицированной сессии. */
    private class CapabilityBroker(
        private val security: PluginBindingAuth,
        private val identity: PluginPackageResolver,
        private val sessionToken: String,
        private val pluginId: String,
        private val certSha256: String,
        private val declaredCapabilities: Set<String>,
        private val grants: PluginGrantStore?,
    ) : ICapabilityBroker.Stub() {
        private fun effectiveGrants(): Set<String> =
            grants?.effectiveGrants(pluginId, certSha256, declaredCapabilities).orEmpty()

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

        override fun getGrants(): Array<String> {
            if (!authorized()) throw SecurityException("plugin session is not authorized")
            return effectiveGrants().sorted().toTypedArray()
        }

        override fun getPluginSessions(): Array<String> {
            if (!authorized()) throw SecurityException("plugin session is not authorized")
            val grants = effectiveGrants()
            if (grants.none { it in setOf("sendPlugin", "onPluginMessage", "getHistory") }) {
                throw SecurityException("plugin session access is not granted")
            }
            return PluginHostRuntime.pluginSessions(pluginId)
        }

        override fun sendPlugin(
            sessionId: String?,
            applicationType: String?,
            payload: ByteArray?,
        ): Boolean {
            if (!authorized()) throw SecurityException("plugin session is not authorized")
            if (PluginCapabilityPolicy.allows(effectiveGrants(), "sendPlugin").not()) {
                throw SecurityException("sendPlugin capability is not granted")
            }
            if (sessionId.isNullOrBlank() || applicationType.isNullOrBlank() || payload == null) {
                return false
            }
            return PluginHostRuntime.sendPlugin(pluginId, sessionId, applicationType, payload)
        }

        override fun getHistory(sessionId: String?, limit: Int): String {
            if (!authorized()) throw SecurityException("plugin session is not authorized")
            if (!PluginCapabilityPolicy.allows(effectiveGrants(), "getHistory")) {
                throw SecurityException("getHistory capability is not granted")
            }
            if (sessionId.isNullOrBlank() || limit <= 0) return "[]"
            val result = PluginHostRuntime.pluginHistory(
                pluginId,
                sessionId,
                limit.coerceAtMost(1000),
            ) ?: throw SecurityException("session is not accessible")
            return result
        }

        override fun sendDm(peerId: String?, payload: ByteArray?): Boolean {
            if (!authorized()) throw SecurityException("plugin session is not authorized")
            if (!PluginCapabilityPolicy.allows(effectiveGrants(), "sendDm")) {
                throw SecurityException("sendDm capability is not granted")
            }
            if (peerId.isNullOrBlank() || payload == null || payload.isEmpty()) return false
            return PluginHostRuntime.sendDm(pluginId, peerId, payload)
        }

        override fun disconnect() {
            if (authorized()) {
                PluginHostRuntime.unregisterConnection(pluginId, sessionToken)
                security.revoke(sessionToken)
            }
        }
    }

    companion object {
        const val ACTION_PLUGIN_HOST = "com.hive.messenger.plugin.ACTION_HOST"
        const val HOST_API_VERSION = PluginHostRuntime.HOST_API_VERSION

        private fun parseInstalledCapabilities(manifestJson: String): Set<String> {
            return com.hive.messenger.core.parsePluginManifest(manifestJson)
                .capabilities.engine.toSet()
        }
    }
}
