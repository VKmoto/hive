package com.hive.messenger.ui.dm

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.core.DirectMessage
import com.hive.messenger.core.DirectMessageStore
import com.hive.messenger.core.DeliveryStatus
import com.hive.messenger.plugin.PluginInviteDm
import com.hive.messenger.transport.TransportMode
import com.hive.messenger.transport.TransportStatus
import com.hive.messenger.ui.components.TransportModeSelector

/**
 * Состояние экрана личных сообщений (DM, spec §7): диалог с партнёром,
 * отправка через mesh-транспорт и приём входящих DM.
 *
 * DM хранятся в [DirectMessageStore] (отдельная сущность, шифрование
 * ключом пары — «доступ к чужим DM технически невозможен»). Отправка идёт
 * через очередь store-and-forward и транспорт; DmState делегирует это
 * [dmSender]-делегату (устанавливается MainActivity: ChatState.sendDm
 * шифрует ключом пары, ставит в очередь и запускает drain). Приём
 * маршрутизируется [com.hive.messenger.ui.chat.ChatState.onIncoming] в
 * [DirectMessageStore], после чего DmState уведомляется через
 * [onIncomingDm] и обновляет открытую ленту.
 *
 * Список DM-партнёров отображается в [com.hive.messenger.ui.chats.ChatsScreen]
 * (единый список чатов, DESIGN.md §5); здесь — только открытый диалог.
 */
class DmState(
    private val store: DirectMessageStore,
    private val selfPeerId: String,
    private val identityKeyPair: com.hive.messenger.core.IdentityKeyPair?,
    private val preferences: android.content.SharedPreferences? = null,
    private val pluginSessionStore: com.hive.messenger.core.PluginSessionStore? = null,
    private val pluginMessageStore: com.hive.messenger.core.PluginMessageStore? = null,
) {
    var draft by mutableStateOf("")
        private set

    /** Партнёр, с которым открыт диалог (null — диалог не открыт). */
    var openPeerId by mutableStateOf<String?>(null)
        private set

    val messages = mutableStateOf<List<DirectMessage>>(emptyList())
    var blockedPeers by mutableStateOf<Set<String>>(
        preferences?.getStringSet("dm_personally_blocked", emptySet())?.toSet() ?: emptySet()
    )
        private set

    fun isBlocked(peer: String): Boolean = peer in blockedPeers

    fun setBlocked(peer: String, blocked: Boolean) {
        blockedPeers = if (blocked) blockedPeers + peer else blockedPeers - peer
        preferences?.edit()?.putStringSet(
            "dm_personally_blocked",
            blockedPeers.toMutableSet(),
        )?.apply()
        if (blocked) draft = ""
    }

    fun onDraftChange(value: String) {
        draft = value
    }

    fun openPeer(peerId: String) {
        openPeerId = peerId
        val deviceSecret = identityKeyPair?.secretKey ?: return
        messages.value = store.list(peerId, 200u, com.hive.messenger.directByteBuffer(deviceSecret))
    }

    fun closePeer() {
        openPeerId = null
        messages.value = emptyList()
    }

    fun acceptPluginInvite(peerId: String, payload: ByteArray): Boolean {
        if (!com.hive.messenger.plugin.PluginInviteDm.isInvite(payload)) return false
        val envelope = com.hive.messenger.plugin.PluginInviteDm.parse(payload) ?: return false
        val sessions = pluginSessionStore ?: return false
        return try {
            var info = try {
                sessions.session(envelope.sessionId)
            } catch (_: Exception) {
                sessions.importInvitation(
                    envelope.sessionId,
                    envelope.gameId,
                    envelope.targetPluginId,
                    peerId,
                    selfPeerId,
                    System.currentTimeMillis().toULong(),
                )
            }
            if (selfPeerId !in info.invitedPeers && selfPeerId !in info.acceptedPeers) {
                return false
            }
            if (selfPeerId !in info.acceptedPeers) {
                info = sessions.acceptInvite(envelope.sessionId, selfPeerId)
            }
            val response = com.hive.messenger.plugin.PluginInviteDm.encodeAccept(
                envelope.sessionId,
                envelope.targetPluginId,
            )
            dmPluginInviteSender?.invoke(
                peerId,
                "plugin-control-${java.util.UUID.randomUUID()}",
                response,
            )
            true
        } catch (_: Exception) {
            false
        }
    }

    /** Обрабатывает ответ Accept/Decline, пришедший инициатору по DM.
     *  Менять состояние может только host этой сессии и только для
     *  приглашённого peer_id. */
    fun resolvePluginInviteControl(
        peerId: String,
        sessionId: String,
        pluginId: String,
        accept: Boolean,
    ): Boolean {
        val sessions = pluginSessionStore ?: return false
        return try {
            val info = sessions.session(sessionId)
            if (info.hostPeerId != selfPeerId ||
                info.pluginId != pluginId ||
                peerId !in info.invitedPeers
            ) {
                return false
            }
            if (accept) {
                sessions.acceptInvite(sessionId, peerId)
            } else {
                sessions.declineInvite(sessionId, peerId)
            }
            true
        } catch (_: Exception) {
            false
        }
    }

    fun declinePluginInvite(peerId: String, payload: ByteArray): Boolean {
        if (!com.hive.messenger.plugin.PluginInviteDm.isInvite(payload)) return false
        val envelope = com.hive.messenger.plugin.PluginInviteDm.parse(payload) ?: return false
        val sessions = pluginSessionStore ?: return false
        return try {
            val info = try {
                sessions.session(envelope.sessionId)
            } catch (_: Exception) {
                sessions.importInvitation(
                    envelope.sessionId,
                    envelope.gameId,
                    envelope.targetPluginId,
                    peerId,
                    selfPeerId,
                    System.currentTimeMillis().toULong(),
                )
            }
            if (selfPeerId in info.invitedPeers) {
                sessions.declineInvite(envelope.sessionId, selfPeerId)
            }
            val response = com.hive.messenger.plugin.PluginInviteDm.encodeDecline(
                envelope.sessionId,
                envelope.targetPluginId,
            )
            dmPluginInviteSender?.invoke(
                peerId,
                "plugin-control-${java.util.UUID.randomUUID()}",
                response,
            )
            true
        } catch (_: Exception) {
            false
        }
    }

    /** Отправляет DM партнёру [openPeerId]: строит [MessageType.DIRECT],
     *  шифрует ключом пары (через ChatState.encryptDm недоступен здесь —
     *  используется общий outbox) и кладёт в очередь store-and-forward.
     *  DM не попадают в групповую ленту/Storage. */
    fun send() {
        val peer = openPeerId ?: return
        if (isBlocked(peer)) return
        val text = draft.trim()
        if (text.isEmpty()) return
        val nowSec = System.currentTimeMillis() / 1000
        val id = "dm-$nowSec-${messages.value.size}"
        val payload = text.toByteArray()
        try {
            // Сохраняем локально как QUEUED (ещё не передано транспорту).
            // Шифрование at rest — устройство-специфичный ключ (device_secret).
            val deviceSecret = identityKeyPair?.secretKey ?: return
            store.insert(
                id,
                selfPeerId,
                peer,
                payload,
                nowSec.toULong(),
                DeliveryStatus.QUEUED,
                com.hive.messenger.directByteBuffer(deviceSecret),
            )
        } catch (_: Exception) {
            return
        }
        messages.value = messages.value + DirectMessage(
            id = id,
            sender = selfPeerId,
            recipient = peer,
            payload = payload,
            createdAt = nowSec.toULong(),
            deliveryStatus = DeliveryStatus.QUEUED,
        )
        draft = ""
        // Постановка в очередь и отправка — через ChatState.sendDm (шифрует
        // ключом пары). DmState делегирует это MainActivity-связке.
        dmSender?.invoke(peer, payload)
    }

    /** Делегат отправки DM: MainActivity связывает DmState с ChatState
     *  (шифрование ключом пары + очередь + drain). Устанавливается
     *  MainActivity. */
    var dmSender: ((peer: String, payload: ByteArray) -> Unit)? = null

    /** Видимое DM-сообщение плагина: тот же id для локальной записи и сети. */
    var dmIdSender: ((peer: String, id: String, payload: ByteArray) -> Boolean)? = null

    fun sendPluginVisibleDm(peerId: String, payload: ByteArray): Boolean {
        if (isBlocked(peerId) || payload.isEmpty()) return false
        val deviceSecret = identityKeyPair?.secretKey ?: return false
        val id = "plugin-dm-${java.util.UUID.randomUUID()}"
        val nowSec = System.currentTimeMillis() / 1000
        return try {
            store.insert(
                id,
                selfPeerId,
                peerId,
                payload,
                nowSec.toULong(),
                DeliveryStatus.QUEUED,
                com.hive.messenger.directByteBuffer(deviceSecret),
            )
            if (openPeerId == peerId) {
                messages.value = store.list(
                    peerId,
                    200u,
                    com.hive.messenger.directByteBuffer(deviceSecret),
                )
            }
            val sent = dmIdSender?.invoke(peerId, id, payload) == true
            if (!sent) {
                try { store.setDeliveryStatus(id, DeliveryStatus.FAILED) } catch (_: Exception) {}
                if (openPeerId == peerId) {
                    messages.value = store.list(
                        peerId,
                        200u,
                        com.hive.messenger.directByteBuffer(deviceSecret),
                    )
                }
            }
            sent
        } catch (_: Exception) {
            false
        }
    }

    /** Отправка структурированного plugin↔plugin приглашения в DM. Возвращает
     *  true только если ChatState поставил зашифрованный конверт в outbox. */
    var dmPluginInviteSender: ((peer: String, id: String, payload: ByteArray) -> Boolean)? = null

    /**
     * Host flow после выбора конкретного человека в Roy-picker: создать
     * приватную сессию, где host — Алиса, и отправить DM-приглашение только
     * этому приглашённому. Список допустимых людей проверяет picker; этот
     * метод не принимает список и не умеет broadcast.
     */
    fun createGameInviteForPeer(
        peerId: String,
        pluginId: String,
        gameId: String,
    ): Boolean {
        val sessions = pluginSessionStore ?: return false
        val sessionId = "plugin-${java.util.UUID.randomUUID()}"
        return try {
            sessions.createSession(
                sessionId,
                gameId,
                pluginId,
                selfPeerId,
                listOf(peerId),
                System.currentTimeMillis().toULong(),
            )
            val sent = createPluginInviteDm(peerId, sessionId, pluginId, gameId)
            if (!sent) {
                try {
                    sessions.closeSession(sessionId, selfPeerId)
                } catch (_: Exception) {
                    // Закрытие — компенсация; исходная ошибка уже false.
                }
            }
            sent
        } catch (_: Exception) {
            false
        }
    }

    /**
     * Создаёт DM-тред (если его ещё нет) и записывает приглашение первым
     * сообщением. Вызывать только после host-проверки допустимой связи.
     */
    fun createPluginInviteDm(
        peerId: String,
        sessionId: String,
        pluginId: String,
        gameId: String,
    ): Boolean {
        if (isBlocked(peerId)) return false
        val deviceSecret = identityKeyPair?.secretKey ?: return false
        val session = try {
            pluginSessionStore?.session(sessionId)
        } catch (_: Exception) {
            null
        } ?: return false
        if (session.hostPeerId != selfPeerId ||
            session.pluginId != pluginId ||
            session.gameId != gameId ||
            peerId !in session.invitedPeers
        ) {
            return false
        }
        val payload = try {
            com.hive.messenger.plugin.PluginInviteDm.encode(sessionId, pluginId, gameId)
        } catch (_: Exception) {
            return false
        }
        val id = "plugin-invite-${java.util.UUID.randomUUID()}"
        val nowSec = System.currentTimeMillis() / 1000
        try {
            store.insert(
                id,
                selfPeerId,
                peerId,
                payload,
                nowSec.toULong(),
                DeliveryStatus.QUEUED,
                com.hive.messenger.directByteBuffer(deviceSecret),
            )
        } catch (_: Exception) {
            return false
        }
        openPeerId = peerId
        messages.value = store.list(
            peerId,
            200u,
            com.hive.messenger.directByteBuffer(deviceSecret),
        )
        val sent = dmPluginInviteSender?.invoke(peerId, id, payload) == true
        if (!sent) {
            try {
                store.setDeliveryStatus(id, DeliveryStatus.FAILED)
            } catch (_: Exception) {
                // Запись могла быть удалена при ошибке локальной БД.
            }
            messages.value = store.list(
                peerId,
                200u,
                com.hive.messenger.directByteBuffer(deviceSecret),
            )
        }
        return sent
    }

    /**
     * Отправка plugin↔plugin Data только принявшим участникам открытой
     * сессии (host уже accepted). Обычный текст DM не используется; каждый
     * удалённый участник получает свой зашифрованный DM-конверт. Личный
     * DM-бан проверяет ChatState.sendPluginPeerDm. Локальная доставка в
     * процесс плагина подключится вместе с IPluginService callback.
     */
    fun sendPluginSessionData(
        sessionId: String,
        pluginId: String,
        applicationType: String,
        payload: ByteArray,
    ): Boolean {
        val sessions = pluginSessionStore ?: return false
        return try {
            val info = sessions.session(sessionId)
            if (info.closed || info.pluginId != pluginId) return false
            if (!sessions.canSend(sessionId, selfPeerId)) return false
            val envelope = com.hive.messenger.plugin.PluginInviteDm.encodeData(
                sessionId,
                pluginId,
                applicationType,
                payload,
            )
            val recipients = sessions.deliveryRecipients(sessionId).filter { it != selfPeerId }
            if (recipients.isEmpty()) return false
            val journalId = "plugin-data-${java.util.UUID.randomUUID()}"
            var allQueued = true
            for (peer in recipients) {
                val messageId = "plugin-data-${java.util.UUID.randomUUID()}"
                if (dmPluginInviteSender?.invoke(peer, messageId, envelope) != true) {
                    allQueued = false
                }
            }
            val localDelivered = com.hive.messenger.plugin.PluginHostRuntime
                .deliverIncomingPluginData(
                    pluginId,
                    sessionId,
                    selfPeerId,
                    applicationType,
                    payload,
                )
            if (allQueued && localDelivered) {
                try {
                    pluginMessageStore?.appendMessage(
                        journalId,
                        sessionId,
                        selfPeerId,
                        pluginId,
                        applicationType,
                        payload,
                        System.currentTimeMillis().toULong(),
                    )
                } catch (_: Exception) {
                    // Доставка уже состоялась; ошибка журнала не должна
                    // провоцировать повторную отправку с новым message id.
                }
            }
            allQueued && localDelivered
        } catch (_: Exception) {
            false
        }
    }

    /** Только открытые сессии, где local peer явно accepted и pluginId совпал. */
    fun pluginSessionIds(pluginId: String): Array<String> {
        val sessions = pluginSessionStore ?: return emptyArray()
        return try {
            sessions.sessionsForPeer(selfPeerId)
                .filter { it.pluginId == pluginId }
                .map { it.sessionId }
                .toTypedArray()
        } catch (_: Exception) {
            emptyArray()
        }
    }

    /** Входящий Data: только участник открытой сессии; доставка плагину
     *  разрешена живым grant onPluginMessage внутри PluginHostRuntime. */
    fun handleIncomingPluginSessionData(
        messageId: String,
        peerId: String,
        sessionId: String,
        pluginId: String,
        applicationType: String,
        payload: ByteArray,
    ): Boolean {
        val sessions = pluginSessionStore ?: return false
        return try {
            val info = sessions.session(sessionId)
            if (info.closed || info.pluginId != pluginId) return false
            if (selfPeerId !in info.acceptedPeers || peerId !in info.acceptedPeers) return false
            val delivered = com.hive.messenger.plugin.PluginHostRuntime.deliverIncomingPluginData(
                pluginId,
                sessionId,
                peerId,
                applicationType,
                payload,
            )
            if (!delivered) return false
            try {
                pluginMessageStore?.appendMessage(
                    messageId,
                    sessionId,
                    peerId,
                    pluginId,
                    applicationType,
                    payload,
                    System.currentTimeMillis().toULong(),
                )
            } catch (_: Exception) {
                return false
            }
            true
        } catch (_: Exception) {
            false
        }
    }

    /** JSON-история plugin-сессии. До вызова проверяются grant getHistory,
     *  pluginId, открытость сессии и участие локального пользователя. */
    fun pluginHistoryJson(pluginId: String, sessionId: String, limit: Int): String? {
        val sessions = pluginSessionStore ?: return null
        val messages = pluginMessageStore ?: return null
        return try {
            val info = sessions.session(sessionId)
            if (info.closed || info.pluginId != pluginId) return null
            if (selfPeerId !in info.acceptedPeers) return null
            val rows = messages.history(sessionId, pluginId, limit.coerceAtLeast(0).toUInt())
            val json = org.json.JSONArray()
            for (row in rows) {
                json.put(
                    org.json.JSONObject()
                        .put("messageId", row.messageId)
                        .put("sessionId", row.sessionId)
                        .put("fromPeerId", row.senderPeerId)
                        .put("applicationType", row.applicationType)
                        .put(
                            "payloadBase64",
                            java.util.Base64.getEncoder().encodeToString(row.payload),
                        )
                        .put("createdAtMs", row.createdAtMs.toLong())
                )
            }
            json.toString()
        } catch (_: Exception) {
            null
        }
    }

    /** Уведомление о приёме DM (вызывается ChatState.handleIncomingDm):
     *  обновляет ленту, если DM относится к открытому диалогу. Точная
     *  маршрутизация по recipient == selfPeerId — этап 17 (membership-лог),
     *  когда DM-поток будет отделён от группового. */
    fun onIncomingDm(dmId: String, sender: String) {
        val peer = openPeerId
        if (peer != null) {
            val deviceSecret = identityKeyPair?.secretKey ?: return
            messages.value = store.list(peer, 200u, com.hive.messenger.directByteBuffer(deviceSecret))
        }
    }
}

@Composable
fun rememberDmState(
    store: DirectMessageStore,
    selfPeerId: String,
    identityKeyPair: com.hive.messenger.core.IdentityKeyPair?,
    preferences: android.content.SharedPreferences? = null,
    pluginSessionStore: com.hive.messenger.core.PluginSessionStore? = null,
    pluginMessageStore: com.hive.messenger.core.PluginMessageStore? = null,
): DmState {
    return remember(store, selfPeerId, identityKeyPair, preferences, pluginSessionStore, pluginMessageStore) {
        DmState(store, selfPeerId, identityKeyPair, preferences, pluginSessionStore, pluginMessageStore)
    }
}

/**
 * Экран личных сообщений (DM, spec §7): диалог с партнёром.
 *
 * Список DM-партнёров отображается в [com.hive.messenger.ui.chats.ChatsScreen]
 * (единый список чатов, DESIGN.md §5). Здесь — только диалог с выбранным
 * партнёром: лента сообщений + поле ввода.
 */
@Composable
fun DmScreen(
    state: DmState,
    selectedTransport: TransportMode = TransportMode.AUTO,
    transportStatus: TransportStatus = TransportStatus(false, false),
    onSelectTransportMode: (TransportMode) -> Unit = {},
) {
    val peer = state.openPeerId ?: return
    DmConversation(
        state = state,
        peerId = peer,
        selectedTransport = selectedTransport,
        transportStatus = transportStatus,
        onSelectTransportMode = onSelectTransportMode,
    )
}

/**
 * Диалог DM с партнёром: лента сообщений + поле ввода.
 */
@Composable
private fun DmConversation(
    state: DmState,
    peerId: String,
    selectedTransport: TransportMode,
    transportStatus: TransportStatus,
    onSelectTransportMode: (TransportMode) -> Unit,
) {
    val messages = state.messages.value
    val blocked = state.isBlocked(peerId)
    Column(modifier = Modifier.fillMaxSize()) {
        TransportModeSelector(
            selected = selectedTransport,
            status = transportStatus,
            onSelect = onSelectTransportMode,
        )
        Row(
            modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (blocked) {
                Text(
                    text = stringResource(R.string.dm_personally_blocked_hint),
                    color = MaterialTheme.colorScheme.error,
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.weight(1f),
                )
            } else {
                Spacer(modifier = Modifier.weight(1f))
            }
            TextButton(onClick = { state.setBlocked(peerId, !blocked) }) {
                Text(
                    stringResource(
                        if (blocked) R.string.dm_personal_unblock_action
                        else R.string.dm_personal_block_action
                    )
                )
            }
        }
        Column(modifier = Modifier.weight(1f)) {
            if (messages.isEmpty()) {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(24.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = stringResource(R.string.dm_empty_hint),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                        textAlign = TextAlign.Center,
                    )
                }
            } else {
                LazyColumn(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(3.dp),
                ) {
                    itemsIndexed(messages, key = { _, message -> message.id }) { index, message ->
                        // Сообщение — последнее в серии, если следующее
                        // принадлежит другому отправителю (или его нет).
                        val next = messages.getOrNull(index + 1)
                        val isLastInSeries = next == null || next.sender != message.sender
                        val previous = messages.getOrNull(index - 1)
                        val isFirstInSeries =
                            previous == null || previous.sender != message.sender
                        DmBubble(
                            message = message,
                            isOutgoing = message.sender != peerId,
                            isLastInSeries = isLastInSeries,
                            isFirstInSeries = isFirstInSeries,
                            onAcceptInvite = {
                                state.acceptPluginInvite(peerId, message.payload)
                            },
                            onDeclineInvite = {
                                state.declinePluginInvite(peerId, message.payload)
                            },
                        )
                    }
                }
            }
        }

        DmInput(
            value = state.draft,
            onValueChange = state::onDraftChange,
            onSend = state::send,
            enabled = !blocked,
        )
    }
}

/**
 * Пузырь DM в стиле Telegram (DESIGN.md §5): скруглённый пузырь с
 * «хвостиком» у последнего в серии, максимум ~75% ширины, время внутри
 * пузыря справа внизу.
 *
 * @param isLastInSeries последний ли в серии отправителя (хвостик пузыря).
 */
@Composable
private fun DmBubble(
    message: DirectMessage,
    isOutgoing: Boolean,
    isLastInSeries: Boolean,
    isFirstInSeries: Boolean,
    onAcceptInvite: () -> Unit = {},
    onDeclineInvite: () -> Unit = {},
) {
    val containerColor = if (isOutgoing) {
        MaterialTheme.colorScheme.primaryContainer
    } else {
        MaterialTheme.colorScheme.surfaceContainerHigh
    }
    val contentColor = if (isOutgoing) {
        MaterialTheme.colorScheme.onPrimaryContainer
    } else {
        MaterialTheme.colorScheme.onSurface
    }

    // Скругление: у последнего в серии — «хвостик» (заострённый угол у
    // края пузыря), у остальных — обычный скруглённый угол.
    val bubbleShape = if (isLastInSeries) {
        if (isOutgoing) {
            RoundedCornerShape(16.dp, 16.dp, 4.dp, 16.dp)
        } else {
            RoundedCornerShape(16.dp, 16.dp, 16.dp, 4.dp)
        }
    } else {
        RoundedCornerShape(16.dp)
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(top = if (isFirstInSeries) 8.dp else 0.dp),
        horizontalArrangement = if (isOutgoing) Arrangement.End else Arrangement.Start,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = 300.dp)
                .clip(bubbleShape)
                .background(containerColor)
                .padding(horizontal = 12.dp, vertical = 8.dp),
        ) {
            val invite = remember(message.payload) { PluginInviteDm.parse(message.payload) }
            if (invite != null) {
                Text(
                    text = stringResource(R.string.plugin_invite_card_title),
                    style = MaterialTheme.typography.titleSmall,
                    color = contentColor,
                )
                Text(
                    text = stringResource(
                        R.string.plugin_invite_card_game,
                        invite.gameId,
                        invite.targetPluginId,
                    ),
                    style = MaterialTheme.typography.bodyMedium,
                    color = contentColor,
                )
                if (!isOutgoing) {
                    Row {
                        TextButton(onClick = onAcceptInvite) {
                            Text(stringResource(R.string.plugin_invite_accept))
                        }
                        TextButton(onClick = onDeclineInvite) {
                            Text(stringResource(R.string.plugin_invite_decline))
                        }
                    }
                }
            } else {
                Text(
                    text = message.payload.toString(Charsets.UTF_8),
                    style = MaterialTheme.typography.bodyLarge,
                    color = contentColor,
                )
            }
            Spacer(modifier = Modifier.height(2.dp))
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.End,
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = formatTime(message.createdAt),
                    style = MaterialTheme.typography.labelSmall,
                    color = contentColor.copy(alpha = 0.7f),
                )
                // Статус доставки (spec §5.5): ✓ — отправлено/ждём ACK,
                // ✓✓ — доставлено, акцентные ✓✓ — прочитано.
                if (isOutgoing) {
                    Spacer(modifier = Modifier.width(4.dp))
                    Text(
                        text = when (message.deliveryStatus) {
                            DeliveryStatus.QUEUED -> "…"
                            DeliveryStatus.SENDING -> "↗"
                            DeliveryStatus.READ -> "✓✓"
                            DeliveryStatus.DELIVERED -> "✓✓"
                            DeliveryStatus.FAILED -> "!"
                            DeliveryStatus.SENT -> "✓"
                        },
                        style = MaterialTheme.typography.labelSmall,
                        color = when (message.deliveryStatus) {
                            DeliveryStatus.FAILED -> MaterialTheme.colorScheme.error
                            DeliveryStatus.READ -> MaterialTheme.colorScheme.primary
                            else -> contentColor.copy(alpha = 0.7f)
                        },
                    )
                }
            }
        }
    }
}

/**
 * Форматирует Unix-время (секунды) в ЧЧ:ММ для пузыря DM.
 */
private fun formatTime(epochSeconds: ULong): String {
    return java.time.Instant.ofEpochSecond(epochSeconds.toLong())
        .atZone(java.time.ZoneId.systemDefault())
        .format(java.time.format.DateTimeFormatter.ofPattern("HH:mm"))
}

/**
 * Поле ввода DM в стиле Telegram: скруглённое поле + круглая кнопка
 * отправки.
 */
@Composable
private fun DmInput(
    value: String,
    onValueChange: (String) -> Unit,
    onSend: () -> Unit,
    enabled: Boolean = true,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OutlinedTextField(
        value = value,
        onValueChange = onValueChange,
        enabled = enabled,
            modifier = Modifier.weight(1f),
            placeholder = { Text(stringResource(R.string.message_input_hint)) },
            singleLine = true,
            shape = RoundedCornerShape(28.dp),
            colors = OutlinedTextFieldDefaults.colors(
                focusedBorderColor = Color.Transparent,
                unfocusedBorderColor = Color.Transparent,
                disabledBorderColor = Color.Transparent,
                focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                disabledContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
            ),
            keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = ImeAction.Send),
        )
        Spacer(modifier = Modifier.width(8.dp))
        // Круглая кнопка отправки (Telegram-стиль).
        Button(
            onClick = onSend,
        enabled = enabled && value.isNotBlank(),
            shape = androidx.compose.foundation.shape.CircleShape,
            contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
            modifier = Modifier.size(48.dp),
        ) {
            Icon(
                Icons.AutoMirrored.Filled.Send,
                contentDescription = stringResource(R.string.dm_send_button),
            )
        }
    }
}
