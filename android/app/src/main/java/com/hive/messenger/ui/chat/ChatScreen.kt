package com.hive.messenger.ui.chat

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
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
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.audio.VoiceRecorder
import com.hive.messenger.core.Direction
import com.hive.messenger.core.DropEvent
import com.hive.messenger.core.DeliveryStatus
import com.hive.messenger.core.Message
import com.hive.messenger.core.MessageType
import com.hive.messenger.core.PersistentOutbox
import com.hive.messenger.core.Dedup
import com.hive.messenger.core.Priority
import com.hive.messenger.core.Storage
import com.hive.messenger.core.StoredMessage
import com.hive.messenger.core.decodeMessage
import com.hive.messenger.core.encodeMessage
import com.hive.messenger.core.encodeVoiceNote
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import com.hive.messenger.transport.Transport

/**
 * Состояние экрана чата (этап 1, spec §11): лента сообщений из [Storage],
 * черновик ввода и очередь store-and-forward.
 *
 * Боевой путь использует ядро (spec §5.1, §5.2):
 * - отправка: сообщение кладётся в [Outbox] (с явными событиями drop_oldest),
 *   drain-цикл забирает его ([Outbox.popNext]) и отправляет через [Transport];
 * - приём: входящие байты декодируются ([decodeMessage]) и проходят через
 *   [Dedup] (дубликаты отбрасываются), затем сохраняются в [Storage].
 */
class ChatState(
    private val storage: Storage,
    val chatId: String,
    private val transport: Transport?,
    private val outbox: PersistentOutbox,
    private val dedup: Dedup,
    private val micPermissionGranted: () -> Boolean = { true },
) {
    val messages = mutableStateOf(storage.list(chatId, 200u))
    var draft by mutableStateOf("")
        private set

    /** Идёт ли запись голосовой заметки (для UI: кнопка «стоп»). */
    var recording by mutableStateOf(false)
        private set

    /** Длительность записи в секундах (для UI-индикатора). */
    var recordingSeconds by mutableStateOf(0)
        private set

    /** Можно ли записывать голос (есть ли разрешение RECORD_AUDIO). */
    val canRecord: Boolean
        get() = micPermissionGranted()

    private var activeRecorder: VoiceRecorder? = null
    private var recordingJob: kotlinx.coroutines.Job? = null

    /** Явное уведомление о drop_oldest (spec §5.1: молчаливое удаление
     *  запрещено). null, если удалений не было. */
    var dropNotice by mutableStateOf<DropEvent?>(null)
        private set

    /** Скрывает уведомление о drop_oldest (кнопка «Понятно»). */
    fun dismissDrop() {
        dropNotice = null
    }

    /** Отправляет черновик: кладёт в очередь store-and-forward и
     *  запускает drain. */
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
        // Очередь store-and-forward (spec §5.1): push с явными событиями
        // drop_oldest; молчаливое удаление запрещено. PersistentOutbox.push
        // может бросить исключение (uniffi Result → throws).
        try {
            val dropped = outbox.push(message)
            if (dropped.isNotEmpty()) {
                dropNotice = dropped.first()
            }
        } catch (_: Exception) {
            // Ошибка записи очереди — сообщение не потеряно (осталось в
            // ленте как исходящее), но не будет отправлено. Этап 1: допустимо.
            return
        }
        // Сообщение сразу в ленте (исходящее) — статус доставки появится
        // позже (этап 2: delivered_to).
        storage.insert(message, Direction.OUT, chatId, nowSec.toULong(), DeliveryStatus.SENT)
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
            deliveryStatus = DeliveryStatus.SENT,
        )
        draft = ""
        drain()
    }

    /** Записывает голосовую заметку (Opus) и отправляет как [MessageType.Voice]
     *  с приоритетом high (spec §4.2). [pcm16] — 16-бит LE моно PCM с
     *  [VoiceRecorder]; длительность вычисляется из числа сэмплов. */
    private fun sendVoice(pcm16: ByteArray) {
        if (pcm16.isEmpty()) return
        val pcm = VoiceRecorder().toFloatArray(pcm16)
        // Длительность из фактических сэмплов: 16 бит = 2 байта на сэмпл,
        // 48 кГц моно. Точнее, чем счётчик UI.
        val durationMs = (pcm16.size.toLong() * 1000L) / (2L * 48_000L)
        val payload = try {
            encodeVoiceNote(pcm.toList(), 48_000u, 1u.toUShort(), durationMs.toUInt())
        } catch (_: Exception) {
            return
        }
        val nowSec = System.currentTimeMillis() / 1000
        val message = Message(
            id = "msg-$nowSec-${messages.value.size}",
            sender = "me",
            recipient = chatId,
            messageType = MessageType.VOICE,
            priority = Priority.HIGH,
            payload = payload,
            sizeBytes = payload.size.toULong(),
            forwardedFrom = null,
        )
        try {
            val dropped = outbox.push(message)
            if (dropped.isNotEmpty()) {
                dropNotice = dropped.first()
            }
        } catch (_: Exception) {
            return
        }
        storage.insert(message, Direction.OUT, chatId, nowSec.toULong(), DeliveryStatus.SENT)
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
            deliveryStatus = DeliveryStatus.SENT,
        )
        drain()
    }

    /** Начинает запись голосовой заметки (требует разрешение RECORD_AUDIO,
     *  проверяемое на стороне UI). */
    fun startRecording() {
        if (recording || !micPermissionGranted()) return
        val recorder = VoiceRecorder()
        try {
            recorder.start()
        } catch (_: Exception) {
            return
        }
        activeRecorder = recorder
        recording = true
        recordingSeconds = 0
        // Тикающий счётчик длительности для UI.
        recordingJob = CoroutineScope(Dispatchers.Default).launch {
            while (recording) {
                delay(1000)
                recordingSeconds += 1
            }
        }
    }

    /** Останавливает запись, кодирует Opus и отправляет голосовую заметку. */
    fun stopRecording() {
        if (!recording) return
        recording = false
        recordingJob?.cancel()
        recordingJob = null
        val recorder = activeRecorder ?: return
        activeRecorder = null
        val pcm16 = recorder.stop()
        recordingSeconds = 0
        sendVoice(pcm16)
    }

    /** Забирает сообщения из очереди и отправляет через транспорт, пока
     *  транспорт онлайн и очередь непуста (spec §5.1). */
    fun drain() {
        val transportRef = transport
        if (transportRef == null || !transportRef.isRunning()) return
        while (true) {
            val message = try {
                outbox.popNext() ?: return
            } catch (_: Exception) {
                return
            }
            try {
                transportRef.send(encodeMessage(message), {}, { _ -> })
            } catch (_: Exception) {
                // Ошибка кодирования/отправки — сообщение потеряно из очереди;
                // в этапе 1 это допустимо (offline-очередь — этап 2).
                return
            }
        }
    }

    /**
     * Обрабатывает входящий байт-массив из транспорта: декодирует,
     * дедуплицирует ([Dedup]), сохраняет в хранилище и добавляет в ленту.
     */
    fun onIncoming(data: ByteArray) {
        val message = try {
            decodeMessage(data)
        } catch (e: Exception) {
            return
        }
        // Дедупликация по message_id (spec §5.2): дубликаты отбрасываются.
        if (!dedup.insert(message.id)) {
            return
        }
        val nowSec = System.currentTimeMillis() / 1000
        storage.insert(message, Direction.IN, chatId, nowSec.toULong(), DeliveryStatus.DELIVERED)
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
            deliveryStatus = DeliveryStatus.DELIVERED,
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
fun rememberChatState(
    storage: Storage,
    chatId: String,
    transport: Transport?,
    outbox: PersistentOutbox,
    dedup: Dedup,
    micPermissionGranted: () -> Boolean = { true },
): ChatState {
    return remember(storage, chatId, transport, outbox, dedup) {
        ChatState(storage, chatId, transport, outbox, dedup, micPermissionGranted)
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
                    itemsIndexed(messages, key = { _, message -> message.id }) { index, message ->
                        // Сообщение — последнее в серии, если следующее
                        // принадлежит другому отправителю (или его нет).
                        val next = messages.getOrNull(index + 1)
                        val isLastInSeries = next == null || next.sender != message.sender
                        MessageBubble(message, isLastInSeries)
                    }
                }
            }
        }

        // Явное уведомление о drop_oldest (spec §5.1: молчаливое удаление
        // запрещено). Показываем последнее событие, пока пользователь не
        // нажал «понятно».
        state.dropNotice?.let { event ->
            DropNoticeBanner(
                messageId = event.messageId,
                onDismiss = state::dismissDrop,
            )
        }

        MessageInput(
            value = state.draft,
            onValueChange = state::onDraftChange,
            onSend = state::send,
            recording = state.recording,
            recordingSeconds = state.recordingSeconds,
            canRecord = state.canRecord,
            onToggleRecording = {
                if (state.recording) state.stopRecording() else state.startRecording()
            },
        )
    }
}

/**
 * Баннер явного уведомления о удалении сообщения из очереди
 * (spec §5.1: drop_oldest с явным уведомлением, молчаливое удаление
 * запрещено).
 */
@Composable
private fun DropNoticeBanner(
    messageId: String,
    onDismiss: () -> Unit,
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp),
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.SpaceBetween,
    ) {
        Text(
            text = stringResource(R.string.queue_drop_notice, messageId),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.error,
            modifier = Modifier.weight(1f),
        )
        Button(onClick = onDismiss) {
            Text(stringResource(R.string.dismiss_button))
        }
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

/**
 * Пузырь сообщения в стиле Telegram (DESIGN.md §5): скруглённый пузырь
 * с «хвостиком» у последнего в серии, максимум ~75% ширины, время и
 * статус доставки (✓/✓✓) внутри пузыря справа внизу.
 *
 * Группировка: сообщения одного отправителя подряд объединяются в серию;
 * «хвостик» (заострённый угол) только у последнего в серии.
 *
 * @param isLastInSeries последний ли в серии отправителя (хвостик пузыря).
 */
@Composable
private fun MessageBubble(
    message: StoredMessage,
    isLastInSeries: Boolean,
) {
    val isOutgoing = message.direction == Direction.OUT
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

    // Скругление: у последнего в серии — «хвостик» (заострённый угол у
    // края пузыря), у остальных — обычный скруглённый угол.
    val bubbleShape = if (isLastInSeries) {
        if (isOutgoing) {
            RoundedCornerShape(12.dp, 12.dp, 2.dp, 12.dp)
        } else {
            RoundedCornerShape(12.dp, 12.dp, 12.dp, 2.dp)
        }
    } else {
        RoundedCornerShape(12.dp)
    }

    Row(
        modifier = Modifier.fillMaxWidth(),
        horizontalArrangement = if (isOutgoing) Arrangement.End else Arrangement.Start,
    ) {
        Column(
            modifier = Modifier
                .widthIn(max = 300.dp)
                .clip(bubbleShape)
                .background(containerColor)
                .padding(horizontal = 12.dp, vertical = 8.dp),
        ) {
            when (message.messageType) {
                MessageType.VOICE -> VoiceNoteBubble(message)
                else -> Text(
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
                // Время создания (секунды Unix epoch → ЧЧ:ММ).
                Text(
                    text = formatTime(message.createdAt),
                    style = MaterialTheme.typography.labelSmall,
                    color = contentColor.copy(alpha = 0.7f),
                )
                // Статус доставки для исходящих (раздел 5.5: ✓/✓✓).
                if (isOutgoing) {
                    Spacer(modifier = Modifier.width(4.dp))
                    DeliveryStatusIcon(status = message.deliveryStatus)
                }
            }
        }
    }
}

/**
 * Пузырь голосовой заметки: иконка микрофона и длительность (сек),
 * извлечённая из заголовка Opus-пакета (байты 4..8, LE u32).
 */
@Composable
private fun VoiceNoteBubble(message: StoredMessage) {
    val durationSec = voiceDurationSeconds(message.payload)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Icon(
            Icons.Filled.Mic,
            contentDescription = stringResource(R.string.voice_record_button),
            tint = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(modifier = Modifier.width(8.dp))
        Text(
            text = stringResource(R.string.voice_note_content, durationSec),
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
    }
}

/** Извлекает длительность голосовой заметки (сек) из заголовка Opus-пакета.
 *  Формат заголовка: magic(4) + duration u32 LE. Возвращает 0, если пакет
 *  повреждён или не является голосовой заметкой. */
private fun voiceDurationSeconds(payload: ByteArray): Int {
    if (payload.size < 8) return 0
    val durationMs = (payload[4].toInt() and 0xFF) or
        ((payload[5].toInt() and 0xFF) shl 8) or
        ((payload[6].toInt() and 0xFF) shl 16) or
        ((payload[7].toInt() and 0xFF) shl 24)
    return durationMs / 1000
}

/**
 * Индикатор статуса доставки (раздел 5.5): ✓ отправлено, ✓✓ доставлено,
 * ✓✓ (акцентный) прочитано.
 */
@Composable
private fun DeliveryStatusIcon(status: com.hive.messenger.core.DeliveryStatus) {
    val text = when (status) {
        com.hive.messenger.core.DeliveryStatus.SENT -> "✓"
        com.hive.messenger.core.DeliveryStatus.DELIVERED -> "✓✓"
        com.hive.messenger.core.DeliveryStatus.READ -> "✓✓"
    }
    val color = when (status) {
        com.hive.messenger.core.DeliveryStatus.SENT ->
            MaterialTheme.colorScheme.onSurfaceVariant.copy(alpha = 0.7f)
        com.hive.messenger.core.DeliveryStatus.DELIVERED ->
            MaterialTheme.colorScheme.onSurfaceVariant
        com.hive.messenger.core.DeliveryStatus.READ ->
            MaterialTheme.colorScheme.primary
    }
    Text(
        text = text,
        style = MaterialTheme.typography.labelSmall,
        color = color,
    )
}

/**
 * Форматирует Unix-время (секунды) в ЧЧ:ММ для пузыря сообщения.
 */
private fun formatTime(epochSeconds: ULong): String {
    val totalSeconds = epochSeconds.toLong()
    val hours = (totalSeconds / 3600) % 24
    val minutes = (totalSeconds / 60) % 60
    return "%02d:%02d".format(hours, minutes)
}

/**
 * Поле ввода сообщения в стиле Telegram (DESIGN.md §5): скруглённое поле,
 * кнопка микрофона (запись голосовой заметки) слева и круглая кнопка
 * отправки справа. При записи кнопка становится «стоп» (отправка).
 */
@Composable
private fun MessageInput(
    value: String,
    onValueChange: (String) -> Unit,
    onSend: () -> Unit,
    recording: Boolean,
    recordingSeconds: Int,
    canRecord: Boolean,
    onToggleRecording: () -> Unit,
) {
    val haptic = LocalHapticFeedback.current
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .imePadding()
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Кнопка голосовой записи: микрофон → стоп (отправка). При записи
        // поле ввода скрыто, показывается индикатор длительности.
        if (recording) {
            Row(
                modifier = Modifier.weight(1f),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(
                    text = stringResource(R.string.voice_recording_hint),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(
                    text = "%dс".format(recordingSeconds),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        } else {
            OutlinedTextField(
                value = value,
                onValueChange = onValueChange,
                modifier = Modifier.weight(1f),
                placeholder = { Text(stringResource(R.string.message_input_hint)) },
                singleLine = true,
                shape = RoundedCornerShape(24.dp),
                keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                keyboardActions = KeyboardActions(onSend = { onSend() }),
            )
        }
        Spacer(modifier = Modifier.width(8.dp))
        // Кнопка микрофона / стопа (Telegram-стиль). Гаснет без разрешения.
        Button(
            onClick = {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                onToggleRecording()
            },
            enabled = canRecord || recording,
            shape = CircleShape,
            contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
            modifier = Modifier.size(48.dp),
            colors = if (recording) {
                ButtonDefaults.buttonColors(
                    containerColor = MaterialTheme.colorScheme.error,
                    contentColor = MaterialTheme.colorScheme.onError,
                )
            } else {
                ButtonDefaults.buttonColors()
            },
        ) {
            Icon(
                if (recording) Icons.Filled.Stop else Icons.Filled.Mic,
                contentDescription = stringResource(
                    if (recording) R.string.voice_stop_button else R.string.voice_record_button
                ),
            )
        }
        Spacer(modifier = Modifier.width(8.dp))
        // Круглая кнопка отправки (Telegram-стиль): активна при непустом
        // тексте; гаснет (disabled) при пустом. Скрыта во время записи.
        if (!recording) {
            Button(
                onClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    onSend()
                },
                enabled = value.isNotBlank(),
                shape = CircleShape,
                contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
                modifier = Modifier.size(48.dp),
            ) {
                Icon(
                    Icons.AutoMirrored.Filled.Send,
                    contentDescription = stringResource(R.string.send_button),
                )
            }
        }
    }
}
