package com.hive.messenger.plugin

import com.hive.messenger.core.PluginPeerEnvelope
import com.hive.messenger.core.PluginPeerKind
import com.hive.messenger.core.encodePluginAccept
import com.hive.messenger.core.encodePluginDecline
import com.hive.messenger.core.encodePluginData
import com.hive.messenger.core.decodePluginPeerEnvelope
import com.hive.messenger.core.encodePluginInvite

/**
 * Структурированное DM-приглашение plugin↔plugin.
 *
 * В DirectMessageStore нет отдельной колонки типа, поэтому приглашение
 * хранится как первый payload DM с явным ASCII magic-префиксом. Обычный
 * текст никогда не начинается с этого префикса и обрабатывается как раньше.
 */
object PluginInviteDm {
    private val prefix = "ROYPLUG1\n".toByteArray(Charsets.US_ASCII)

    fun encode(sessionId: String, pluginId: String, gameId: String): ByteArray {
        val envelope = encodePluginInvite(sessionId, pluginId, gameId)
        return prefix + envelope
    }

    fun encodeAccept(sessionId: String, pluginId: String): ByteArray {
        val envelope = encodePluginAccept(sessionId, pluginId)
        return prefix + envelope
    }

    fun encodeDecline(sessionId: String, pluginId: String): ByteArray {
        val envelope = encodePluginDecline(sessionId, pluginId)
        return prefix + envelope
    }

    fun encodeData(
        sessionId: String,
        pluginId: String,
        applicationType: String,
        payload: ByteArray,
    ): ByteArray {
        val envelope = encodePluginData(sessionId, pluginId, applicationType, payload)
        return prefix + envelope
    }

    fun parse(payload: ByteArray): PluginPeerEnvelope? {
        if (payload.size <= prefix.size) return null
        for (index in prefix.indices) {
            if (payload[index] != prefix[index]) return null
        }
        return try {
            decodePluginPeerEnvelope(payload.copyOfRange(prefix.size, payload.size))
        } catch (_: Exception) {
            null
        }
    }

    fun isInvite(payload: ByteArray): Boolean =
        parse(payload)?.kind == PluginPeerKind.INVITE

    fun isValid(payload: ByteArray): Boolean = parse(payload) != null
}
