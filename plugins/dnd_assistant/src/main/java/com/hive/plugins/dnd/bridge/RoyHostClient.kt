package com.hive.plugins.dnd.bridge

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.ServiceConnection
import android.os.IBinder
import com.hive.messenger.plugin.ICapabilityBroker
import com.hive.messenger.plugin.IPluginHostService
import com.hive.messenger.plugin.IPluginService

data class PluginMessageEvent(
    val sessionId: String,
    val fromPeerId: String,
    val applicationType: String,
    val payload: ByteArray,
)

/**
 * Клиент к Roy plugin-хосту. Соединение техническое: одноразовый launchToken
 * приходит только из host launch flow (например, Intent extra `launch_token`),
 * не логируется и не хранится на диске. Без токена handshake вернёт null.
 */
class RoyHostClient(
    context: Context,
    private val pluginId: String,
    private val listener: (String, PluginMessageEvent?) -> Unit = { _, _ -> },
) {
    private val appContext = context.applicationContext

    @Volatile
    private var host: IPluginHostService? = null

    @Volatile
    private var broker: ICapabilityBroker? = null

    @Volatile
    var status: String = "disconnected"
        private set

    private var bound = false
    private var token: String? = null

    private val callback = object : IPluginService.Stub() {
        override fun onPluginMessage(
            sessionId: String?,
            fromPeerId: String?,
            applicationType: String?,
            payload: ByteArray?,
        ): Boolean {
            if (sessionId == null || fromPeerId == null || applicationType == null || payload == null) {
                return false
            }
            listener("message", PluginMessageEvent(sessionId, fromPeerId, applicationType, payload))
            return true
        }
    }

    private val connection = object : ServiceConnection {
        override fun onServiceConnected(name: ComponentName?, binder: IBinder?) {
            val service = IPluginHostService.Stub.asInterface(binder) ?: return
            host = service
            val launchToken = token
            if (launchToken == null) {
                status = "missing_token"
                listener(status, null)
                return
            }
            status = try {
                broker = service.connect(pluginId, launchToken, callback)
                if (broker == null) "authentication_failed" else "connected"
            } catch (_: Exception) {
                broker = null
                "host_rejected"
            }
            // Одноразовый секрет больше не нужен после connect.
            token = null
            listener(status, null)
        }

        override fun onServiceDisconnected(name: ComponentName?) {
            broker = null
            host = null
            status = "disconnected"
            listener(status, null)
        }
    }

    fun connect(launchToken: String): Boolean {
        if (launchToken.isBlank() || bound) return false
        token = launchToken
        val intent = Intent("com.hive.messenger.plugin.ACTION_HOST")
            .setPackage("com.hive.messenger")
        return try {
            bound = appContext.bindService(intent, connection, Context.BIND_AUTO_CREATE)
            status = if (bound) "binding" else "host_not_found"
            listener(status, null)
            bound
        } catch (_: Exception) {
            token = null
            status = "host_not_found"
            listener(status, null)
            false
        }
    }

    fun ping(): Boolean = try { broker?.ping() == true } catch (_: Exception) { false }

    fun getGrants(): List<String> = try {
        broker?.getGrants()?.toList().orEmpty()
    } catch (_: Exception) {
        emptyList()
    }

    fun getHistory(sessionId: String, limit: Int = 100): String? = try {
        broker?.getHistory(sessionId, limit)
    } catch (_: Exception) {
        null
    }

    /** Открытые сессии этого pluginId, где пользователь уже принял invite. */
    fun getPluginSessions(): List<String> = try {
        broker?.getPluginSessions()?.toList().orEmpty()
    } catch (_: Exception) {
        emptyList()
    }

    fun sendPlugin(sessionId: String, applicationType: String, payload: ByteArray): Boolean = try {
        broker?.sendPlugin(sessionId, applicationType, payload) == true
    } catch (_: Exception) {
        false
    }

    fun disconnect() {
        try { broker?.disconnect() } catch (_: Exception) {}
        broker = null
        host = null
        token = null
        if (bound) {
            try { appContext.unbindService(connection) } catch (_: Exception) {}
            bound = false
        }
        status = "disconnected"
        listener(status, null)
    }
}
