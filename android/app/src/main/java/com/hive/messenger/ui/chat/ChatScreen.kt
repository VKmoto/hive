package com.hive.messenger.ui.chat

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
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
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.core.Direction
import com.hive.messenger.core.Message
import com.hive.messenger.core.MessageType
import com.hive.messenger.core.Priority
import com.hive.messenger.core.Storage
import com.hive.messenger.core.StoredMessage
import com.hive.messenger.core.decodeMessage
import com.hive.messenger.core.encodeMessage
import com.hive.messenger.transport.Transport

/**
 * Состояние экрана чата (этап 1, spec §11): лента сообщений из
 * [Storage] и черновик ввода. Отправка кодирует сообщение ([encodeMessage]),
 * пишет в хранилище и отправляет через [Transport]; входящие байты
 * декодируются ([decodeMessage]), сохраняются и добавляются в ленту.
 */
class ChatState(
    private val storage: Storage,
    val chatId: String,
    private val transport: Transport?,
) {
    val messages = mutableStateOf(storage.list(chatId, 200u))
    var draft by mutableStateOf("")
        private set

    /** Отправляет черновик: кодирует, пишет в хранилище, шлёт через транспорт. */
    fun send() {
        val text = draft.trim()
        if (text.isEmpty()) return
        val payload = text.toByteArray()
        val nowSec = System.currentTimeMillis() / 1000
        val message = Message(
            id = "msg-$nowSec-${messages.value.size}",
            sender = "me",
            recipient = chatId,
            messageType = MessageType.TEXT,
            priority = Priority.HIGH,
            payload = payload,
            sizeBytes = payload.size.toULong(),
            forwardedFrom = null,
        )
        storage.insert(message, Direction.OUT, chatId, nowSec.toULong())
        messages.value = messages.value + StoredMessage(
            id = message.id,
            sender = message.sender,
            recipient = message.recipient,
            messageType = message.messageType,
            priority = message.priority,
            payload = message.payload,
            sizeBytes = message.sizeBytes,
            forwardedFrom = null,
            direction = Direction.OUT,
            chatId = chatId,
            createdAt = nowSec.toULong(),
        )
        draft = ""

        // Отправка через транспорт (если запущен). encodeMessage бросает
        // исключение при ошибке кодирования (uniffi Result → throws).
        val transportRef = transport
        if (transportRef != null) {
            try {
                transportRef.send(encodeMessage(message), {}, { _ -> })
            } catch (_: Exception) {
                // Ошибка кодирования — сообщение уже в хранилище.
            }
        }
    }

    /**
     * Обрабатывает входящий байт-массив из транспорта: декодирует,
     * сохраняет в хранилище и добавляет в ленту.
     */
    fun onIncoming(data: ByteArray) {
        val message = try {
            decodeMessage(data)
        } catch (e: Exception) {
            return
        }
        val nowSec = System.currentTimeMillis() / 1000
        storage.insert(message, Direction.IN, chatId, nowSec.toULong())
        messages.value = messages.value + StoredMessage(
            id = message.id,
            sender = message.sender,
            recipient = message.recipient,
            messageType = message.messageType,
            priority = message.priority,
            payload = message.payload,
            sizeBytes = message.sizeBytes,
            forwardedFrom = null,
            direction = Direction.IN,
            chatId = chatId,
            createdAt = nowSec.toULong(),
        )
    }

    fun onDraftChange(value: String) {
        draft = value
    }

    /** Добавляет входящее сообщение (сетевой слой A.2b). */
    fun appendIncoming(message: StoredMessage) {
        messages.value = messages.value + message
    }
}

@Composable
fun rememberChatState(storage: Storage, chatId: String, transport: Transport?): ChatState {
    return remember(storage, chatId, transport) {
        ChatState(storage, chatId, transport)
    }
}

/**
 * Экран чата: лента сообщений + поле ввода.
 *
 * Сообщения в хронологическом порядке (старые сверху); исходящие
 * выравниваются вправо, входящие — влево. Лента прокручивается к
 * последнему сообщению при обновлении.
 */
@Composable
fun ChatScreen(state: ChatState) {
    val listState = rememberLazyListState()
    val messages = state.messages.value

    LaunchedEffect(messages.size) {
        if (messages.isNotEmpty()) {
            listState.animateScrollToItem(messages.lastIndex)
        }
    }

    Column(
        modifier = Modifier
            .fillMaxSize()
            .padding(bottom = 4.dp),
    ) {
        Column(modifier = Modifier.weight(1f)) {
            if (messages.isEmpty()) {
                EmptyChatHint()
            } else {
                LazyColumn(
                    state = listState,
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(horizontal = 12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    items(messages, key = { it.id }) { message ->
                        MessageBubble(message)
                    }
                }
            }
        }

        MessageInput(
            value = state.draft,
            onValueChange = state::onDraftChange,
            onSend = state::send,
        )
    }
}

@Composable
private fun EmptyChatHint() {
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(24.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(
            text = stringResource(R.string.chat_empty_hint),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
            textAlign = TextAlign.Center,
        )
    }
}

@Composable
private fun MessageBubble(message: StoredMessage) {
    val isOutgoing = message.direction == Direction.OUT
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

@Composable
private fun MessageInput(
    value: String,
    onValueChange: (String) -> Unit,
    onSend: () -> Unit,
) {
    val haptic = LocalHapticFeedback.current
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
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
            keyboardActions = KeyboardActions(onSend = { onSend() }),
        )
        Spacer(modifier = Modifier.width(8.dp))
        Button(
            onClick = {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onSend()
            },
            enabled = value.isNotBlank(),
        ) {
            Icon(
                Icons.AutoMirrored.Filled.Send,
                contentDescription = stringResource(R.string.send_button),
            )
        }
    }
}
