package com.hive.messenger.plugin

import android.content.Context
import android.os.IBinder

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

    @Volatile
    private var sendPluginHandler: ((String, String, String, ByteArray) -> Boolean)? = null

    @Volatile
    private var historyHandler: ((String, String, Int) -> String?)? = null

    @Volatile
    private var sendDmHandler: ((String, String, ByteArray) -> Boolean)? = null

    @Volatile
    private var sessionsHandler: ((String) -> Array<String>)? = null

    private data class Connection(
        val sessionToken: String,
        val callback: IPluginService,
        val liveGrants: () -> Set<String>,
        val death: IBinder.DeathRecipient,
    )

    private val connections = HashMap<String, Connection>()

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

    /** Регистрируется самим broker только после полной аутентификации. */
    fun registerConnection(
        pluginId: String,
        sessionToken: String,
        callback: IPluginService,
        liveGrants: () -> Set<String>,
    ): Boolean {
        val death = IBinder.DeathRecipient { unregisterConnection(pluginId, sessionToken) }
        return try {
            callback.asBinder().linkToDeath(death, 0)
            val replaced = synchronized(this) {
                val old = connections.put(pluginId, Connection(sessionToken, callback, liveGrants, death))
                old
            }
            replaced?.let {
                try { it.callback.asBinder().unlinkToDeath(it.death, 0) } catch (_: Exception) {}
                bindingAuth?.revoke(it.sessionToken)
            }
            true
        } catch (_: Exception) {
            try { callback.asBinder().unlinkToDeath(death, 0) } catch (_: Exception) {}
            false
        }
    }

    fun unregisterConnection(pluginId: String, sessionToken: String) {
        val removed = synchronized(this) {
            val current = connections[pluginId]
            if (current?.sessionToken == sessionToken) connections.remove(pluginId) else null
        }
        if (removed != null) {
            bindingAuth?.revoke(sessionToken)
            try { removed.callback.asBinder().unlinkToDeath(removed.death, 0) } catch (_: Exception) {}
        }
    }

    fun clearConnections() {
        val old = synchronized(this) {
            val values = connections.values.toList()
            connections.clear()
            values
        }
        for (connection in old) {
            bindingAuth?.revoke(connection.sessionToken)
            try {
                connection.callback.asBinder().unlinkToDeath(connection.death, 0)
            } catch (_: Exception) {
                // Процесс уже мёртв.
            }
        }
    }

    /** Вызывается host-логикой после проверки сессии/accepted и до ACK. */
    fun deliverIncomingPluginData(
        pluginId: String,
        sessionId: String,
        fromPeerId: String,
        applicationType: String,
        payload: ByteArray,
    ): Boolean {
        val connection = synchronized(this) { connections[pluginId] } ?: return false
        val allowed = try { connection.liveGrants() } catch (_: Exception) { emptySet() }
        if ("onPluginMessage" !in allowed) return false
        return try {
            connection.callback.onPluginMessage(
                sessionId,
                fromPeerId,
                applicationType,
                payload,
            )
        } catch (_: Exception) {
            unregisterConnection(pluginId, connection.sessionToken)
            false
        }
    }

    /** Устанавливается MainActivity: проверки сессии/capability уже в broker. */
    fun setSendPluginHandler(handler: (String, String, String, ByteArray) -> Boolean) {
        sendPluginHandler = handler
    }

    fun sendPlugin(
        pluginId: String,
        sessionId: String,
        applicationType: String,
        payload: ByteArray,
    ): Boolean = sendPluginHandler?.invoke(pluginId, sessionId, applicationType, payload) == true

    fun setHistoryHandler(handler: (String, String, Int) -> String?) {
        historyHandler = handler
    }

    fun pluginHistory(pluginId: String, sessionId: String, limit: Int): String? =
        historyHandler?.invoke(pluginId, sessionId, limit)

    fun setSendDmHandler(handler: (String, String, ByteArray) -> Boolean) {
        sendDmHandler = handler
    }

    fun sendDm(pluginId: String, peerId: String, payload: ByteArray): Boolean =
        sendDmHandler?.invoke(pluginId, peerId, payload) == true

    fun setSessionsHandler(handler: (String) -> Array<String>) {
        sessionsHandler = handler
    }

    fun pluginSessions(pluginId: String): Array<String> =
        sessionsHandler?.invoke(pluginId) ?: emptyArray()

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
