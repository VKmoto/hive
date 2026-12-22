package com.hive.messenger.ui.dm

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.core.DirectMessage
import com.hive.messenger.core.DirectMessageStore

/**
 * Состояние экрана личных сообщений (DM, spec §7): диалог с партнёром и
 * отправка. DM хранятся в [DirectMessageStore] (отдельная сущность,
 * шифрование ключом пары — «доступ к чужим DM технически невозможен»).
 *
 * Список DM-партнёров отображается в [com.hive.messenger.ui.chats.ChatsScreen]
 * (единый список чатов, DESIGN.md §5); здесь — только открытый диалог.
 */
class DmState(
    private val store: DirectMessageStore,
    private val selfPeerId: String,
) {
    var draft by mutableStateOf("")
        private set

    /** Партнёр, с которым открыт диалог (null — диалог не открыт). */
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
 * Экран личных сообщений (DM, spec §7): диалог с партнёром.
 *
 * Список DM-партнёров отображается в [com.hive.messenger.ui.chats.ChatsScreen]
 * (единый список чатов, DESIGN.md §5). Здесь — только диалог с выбранным
 * партнёром: лента сообщений + поле ввода.
 */
@Composable
fun DmScreen(state: DmState) {
    val peer = state.openPeerId ?: return
    DmConversation(state = state, peerId = peer)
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
