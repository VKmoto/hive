package com.hive.messenger.ui.dm

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material3.Button
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.core.DirectMessage
import com.hive.messenger.core.DirectMessageStore
import com.hive.messenger.core.PeerSummary

/**
 * Состояние экрана личных сообщений (DM, spec §7): список партнёров и
 * отправка. DM хранятся в [DirectMessageStore] (отдельная сущность,
 * шифрование ключом пары — «доступ к чужим DM технически невозможен»).
 */
class DmState(
    private val store: DirectMessageStore,
    private val selfPeerId: String,
) {
    val peers = mutableStateOf(store.listPeers(selfPeerId))
    var draft by mutableStateOf("")
        private set

    /** Партнёр, с которым открыт диалог (null — список партнёров). */
    var openPeerId by mutableStateOf<String?>(null)
        private set

    val messages = mutableStateOf<List<DirectMessage>>(emptyList())

    fun onDraftChange(value: String) {
        draft = value
    }

    fun openPeer(peerId: String) {
        openPeerId = peerId
        messages.value = store.list(peerId, 200u)
    }

    fun closePeer() {
        openPeerId = null
        messages.value = emptyList()
        peers.value = store.listPeers(selfPeerId)
    }

    /** Отправляет DM партнёру [openPeerId]. */
    fun send() {
        val peer = openPeerId ?: return
        val text = draft.trim()
        if (text.isEmpty()) return
        val nowSec = System.currentTimeMillis() / 1000
        val id = "dm-$nowSec-${messages.value.size}"
        try {
            store.insert(id, selfPeerId, peer, text.toByteArray(), nowSec.toULong())
        } catch (_: Exception) {
            return
        }
        messages.value = messages.value + DirectMessage(
            id = id,
            sender = selfPeerId,
            recipient = peer,
            payload = text.toByteArray(),
            createdAt = nowSec.toULong(),
        )
        draft = ""
    }
}

@Composable
fun rememberDmState(store: DirectMessageStore, selfPeerId: String): DmState {
    return remember(store, selfPeerId) {
        DmState(store, selfPeerId)
    }
}

/**
 * Экран личных сообщений: список партнёров или диалог с партнёром.
 */
@Composable
fun DmScreen(state: DmState) {
    val peer = state.openPeerId
    if (peer == null) {
        PeerList(state = state, onOpenPeer = state::openPeer)
    } else {
        DmConversation(state = state, peerId = peer)
    }
}

/**
 * Список DM-партнёров (spec §7: личные сообщения между участниками).
 */
@Composable
private fun PeerList(
    state: DmState,
    onOpenPeer: (String) -> Unit,
) {
    val peers = state.peers.value
    Column(modifier = Modifier.fillMaxSize()) {
        if (peers.isEmpty()) {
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
                )
            }
        } else {
            LazyColumn(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(horizontal = 12.dp),
                verticalArrangement = Arrangement.spacedBy(8.dp),
            ) {
                items(peers, key = { it.peerId }) { peer ->
                    PeerCard(peer = peer, onClick = { onOpenPeer(peer.peerId) })
                }
            }
        }
    }
}

/**
 * Карточка DM-партнёра: аватар-заглушка + peer_id + количество сообщений.
 */
@Composable
private fun PeerCard(
    peer: PeerSummary,
    onClick: () -> Unit,
) {
    Card(
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick),
    ) {
        Row(
            modifier = Modifier
                .fillMaxWidth()
                .padding(12.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Column(
                modifier = Modifier.size(40.dp),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.Center,
            ) {
                Text(
                    text = peer.peerId.take(1).uppercase(),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            Spacer(modifier = Modifier.width(12.dp))
            Column(modifier = Modifier.weight(1f)) {
                Text(
                    text = peer.peerId,
                    style = MaterialTheme.typography.titleSmall,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                Text(
                    text = stringResource(R.string.dm_peer_message_count, peer.messageCount.toInt()),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
    }
}

/**
 * Диалог DM с партнёром: лента сообщений + поле ввода.
 */
@Composable
private fun DmConversation(
    state: DmState,
    peerId: String,
) {
    val messages = state.messages.value
    Column(modifier = Modifier.fillMaxSize()) {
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
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(messages, key = { it.id }) { message ->
                        DmBubble(message = message, isOutgoing = message.sender != peerId)
                    }
                }
            }
        }

        DmInput(
            value = state.draft,
            onValueChange = state::onDraftChange,
            onSend = state::send,
        )
    }
}

/**
 * Пузырь DM: исходящие вправо, входящие влево.
 */
@Composable
private fun DmBubble(message: DirectMessage, isOutgoing: Boolean) {
    val alignment = if (isOutgoing) Alignment.End else Alignment.Start
    val containerColor = if (isOutgoing) {
        MaterialTheme.colorScheme.primaryContainer
    } else {
        MaterialTheme.colorScheme.surfaceVariant
    }
    val contentColor = if (isOutgoing) {
        MaterialTheme.colorScheme.onPrimaryContainer
    } else {
        MaterialTheme.colorScheme.onSurfaceVariant
    }

    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = if (isOutgoing) Arrangement.End else Arrangement.Start,
    ) {
        Card(
            shape = RoundedCornerShape(12.dp),
            colors = CardDefaults.cardColors(
                containerColor = containerColor,
                contentColor = contentColor,
            ),
        ) {
            Text(
                text = message.payload.toString(Charsets.UTF_8),
                style = MaterialTheme.typography.bodyLarge,
                modifier = Modifier.padding(horizontal = 12.dp, vertical = 8.dp),
            )
        }
    }
}

/**
 * Поле ввода DM.
 */
@Composable
private fun DmInput(
    value: String,
    onValueChange: (String) -> Unit,
    onSend: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .imePadding()
            .padding(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        OutlinedTextField(
            value = value,
            onValueChange = onValueChange,
            modifier = Modifier.weight(1f),
            placeholder = { Text(stringResource(R.string.message_input_hint)) },
            singleLine = true,
            keyboardOptions = androidx.compose.foundation.text.KeyboardOptions(imeAction = ImeAction.Send),
        )
        Spacer(modifier = Modifier.width(8.dp))
        Button(
            onClick = onSend,
            enabled = value.isNotBlank(),
        ) {
            Icon(
                Icons.AutoMirrored.Filled.Send,
                contentDescription = stringResource(R.string.dm_send_button),
            )
        }
    }
}