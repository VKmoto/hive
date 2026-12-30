package com.hive.messenger.ui.settings

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboardManager
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.hive.messenger.R
import com.hive.messenger.ProfileStore
import com.hive.messenger.diagnostics.DiagnosticsLog
import com.hive.messenger.diagnostics.DiagnosticsUploader
import com.hive.messenger.core.IdentityKeyPair
import kotlinx.coroutines.delay
import com.hive.messenger.core.PersistentOutbox
import com.hive.messenger.core.QueueLimits
import com.hive.messenger.core.defaultQueueLimits

/**
 * Причина отказа сохранения лимитов (для отображения через строковые
 * ресурсы — i18n, AGENTS.md §2).
 */
enum class SettingsError {
    InvalidLimits,
    LimitsTooLarge,
    SaveFailed,
}

/**
 * Состояние экрана настроек очереди отправки (этап 2, spec §5.1).
 *
 * Пользователь может **уменьшить** лимиты очереди (по числу сообщений на
 * устройство, по байтам и на получателя). Увеличение сверх максимумов
 * спецификации не предусмотрено — значения валидируются по
 * [defaultQueueLimits]. После сохранения очередь приводится к новому
 * состоянию (drop_oldest с явными событиями — молчаливое удаление
 * запрещено, spec §5.1).
 *
 * Лимиты хранятся в памяти [PersistentOutbox] до перезапуска (персистентное
 * сохранение — этап 3).
 */
class SettingsState(
    private val outbox: PersistentOutbox,
    private val profileStore: ProfileStore? = null,
) {
    private val defaults = defaultQueueLimits()

    /** Максимум по числу сообщений на устройство (spec §5.1). */
    val maxMessages: ULong = defaults.maxMessages

    /** Максимум по байтам на устройство (spec §5.1). */
    val maxBytes: ULong = defaults.maxBytes

    /** Максимум сообщений на получателя (spec §5.1). */
    val maxPerRecipient: ULong = defaults.maxPerRecipient

    var maxMessagesText by mutableStateOf(defaults.maxMessages.toLong().toString())
    var maxBytesMiBText by mutableStateOf((defaults.maxBytes / (1024uL * 1024uL)).toLong().toString())
    var maxPerRecipientText by mutableStateOf(defaults.maxPerRecipient.toLong().toString())
    var error by mutableStateOf<SettingsError?>(null)
    var saved by mutableStateOf(false)
    var droppedCount by mutableStateOf(0)
    var displayNameText by mutableStateOf(profileStore?.ownName().orEmpty())
    var nameSaved by mutableStateOf(false)

    fun saveDisplayName() {
        nameSaved = profileStore?.saveOwnName(displayNameText) == true
    }

    /** Сохраняет лимиты: валидирует, применяет через [PersistentOutbox.setLimits]. */
    fun save() {
        saved = false
        error = null
        val messages = maxMessagesText.toLongOrNull()
        val bytesMiB = maxBytesMiBText.toLongOrNull()
        val perRecipient = maxPerRecipientText.toLongOrNull()
        if (messages == null || bytesMiB == null || perRecipient == null ||
            messages <= 0L || bytesMiB <= 0L || perRecipient <= 0L
        ) {
            error = SettingsError.InvalidLimits
            return
        }
        val newLimits = QueueLimits(
            maxMessages = messages.toULong(),
            maxBytes = bytesMiB.toULong() * (1024uL * 1024uL),
            maxPerRecipient = perRecipient.toULong(),
        )
        if (newLimits.maxMessages > maxMessages ||
            newLimits.maxBytes > maxBytes ||
            newLimits.maxPerRecipient > maxPerRecipient
        ) {
            error = SettingsError.LimitsTooLarge
            return
        }
        try {
            val dropped = outbox.setLimits(newLimits)
            droppedCount = dropped.size
            saved = true
        } catch (_: Exception) {
            error = SettingsError.SaveFailed
        }
    }
}

@Composable
fun rememberSettingsState(
    outbox: PersistentOutbox,
    profileStore: ProfileStore? = null,
): SettingsState {
    return remember(outbox, profileStore) { SettingsState(outbox, profileStore) }
}

/**
 * Экран настроек очереди отправки (этап 2, spec §5.1): три поля лимитов
 * (сообщения на устройство, байты на устройство в МиБ, сообщения на
 * получателя) + кнопка «Сохранить». Значения по умолчанию — максимумы
 * спецификации; пользователь может только уменьшить.
 */
@Composable
fun SettingsScreen(
    state: SettingsState,
    identityKeyPair: IdentityKeyPair? = null,
    onOpenGames: () -> Unit = {},
) {
    var showDiagnostics by remember { mutableStateOf(false) }
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Button(onClick = onOpenGames, modifier = Modifier.fillMaxWidth()) {
            Text(stringResource(R.string.games_title))
        }
        OutlinedTextField(
            value = state.displayNameText,
            onValueChange = {
                state.displayNameText = it
                state.nameSaved = false
            },
            label = { Text(stringResource(R.string.settings_display_name)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        Spacer(modifier = Modifier.height(8.dp))
        Text(
            text = stringResource(R.string.settings_display_name_hint),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(modifier = Modifier.height(8.dp))
        Button(onClick = { state.saveDisplayName() }) {
            Text(stringResource(R.string.settings_display_name_save))
        }
        if (state.nameSaved) {
            Text(
                text = stringResource(R.string.settings_display_name_saved),
                color = MaterialTheme.colorScheme.primary,
                style = MaterialTheme.typography.bodySmall,
            )
        }
        Spacer(modifier = Modifier.height(20.dp))
        Text(
            text = stringResource(R.string.settings_queue_limits_title),
            style = MaterialTheme.typography.titleMedium,
        )
        Spacer(modifier = Modifier.height(4.dp))
        Text(
            text = stringResource(R.string.settings_queue_limits_hint),
            style = MaterialTheme.typography.bodySmall,
            color = MaterialTheme.colorScheme.onSurfaceVariant,
        )
        Spacer(modifier = Modifier.height(16.dp))

        OutlinedTextField(
            value = state.maxMessagesText,
            onValueChange = { state.maxMessagesText = it },
            label = { Text(stringResource(R.string.settings_max_messages)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Number,
                imeAction = ImeAction.Next,
            ),
        )
        Spacer(modifier = Modifier.height(8.dp))

        OutlinedTextField(
            value = state.maxBytesMiBText,
            onValueChange = { state.maxBytesMiBText = it },
            label = { Text(stringResource(R.string.settings_max_bytes_mib)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Number,
                imeAction = ImeAction.Next,
            ),
        )
        Spacer(modifier = Modifier.height(8.dp))

        OutlinedTextField(
            value = state.maxPerRecipientText,
            onValueChange = { state.maxPerRecipientText = it },
            label = { Text(stringResource(R.string.settings_max_per_recipient)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            keyboardOptions = KeyboardOptions(
                keyboardType = KeyboardType.Number,
                imeAction = ImeAction.Done,
            ),
        )
        Spacer(modifier = Modifier.height(16.dp))

        Button(onClick = state::save) {
            Text(stringResource(R.string.settings_save_button))
        }

        state.error?.let { err ->
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = stringResource(
                    when (err) {
                        SettingsError.InvalidLimits -> R.string.settings_invalid_limits
                        SettingsError.LimitsTooLarge -> R.string.settings_limits_too_large
                        SettingsError.SaveFailed -> R.string.settings_save_failed
                    }
                ),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodyMedium,
            )
        }

        if (state.saved) {
            Spacer(modifier = Modifier.height(8.dp))
            HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))
            Text(
                text = stringResource(R.string.settings_saved),
                color = MaterialTheme.colorScheme.primary,
                style = MaterialTheme.typography.bodyMedium,
            )
            if (state.droppedCount > 0) {
                Spacer(modifier = Modifier.height(4.dp))
                Text(
                    text = stringResource(R.string.settings_dropped_messages, state.droppedCount),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        Spacer(modifier = Modifier.height(16.dp))
        HorizontalDivider(modifier = Modifier.padding(vertical = 8.dp))
        Button(onClick = { showDiagnostics = true }) {
            Text(stringResource(R.string.settings_diagnostics_open))
        }
    }
    if (showDiagnostics) {
        DiagnosticsDialog(identityKeyPair, onDismiss = { showDiagnostics = false })
    }
}

/** Живой журнал событий транспорта/доставки. Текстовый блок можно выделить
 *  или полностью скопировать и передать разработчику. */
@Composable
private fun DiagnosticsDialog(identityKeyPair: IdentityKeyPair?, onDismiss: () -> Unit) {
    val clipboard = LocalClipboardManager.current
    var text by remember { mutableStateOf(DiagnosticsLog.snapshot()) }
    var copied by remember { mutableStateOf(false) }
    var sending by remember { mutableStateOf(false) }
    var uploadId by remember { mutableStateOf<String?>(null) }
    var uploadFailed by remember { mutableStateOf(false) }
    LaunchedEffect(Unit) {
        while (true) {
            delay(500)
            text = DiagnosticsLog.snapshot()
        }
    }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.settings_diagnostics_title)) },
        text = {
            Column {
                Text(
                    text = stringResource(R.string.settings_diagnostics_hint),
                    style = MaterialTheme.typography.bodySmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(modifier = Modifier.height(8.dp))
                SelectionContainer(
                    modifier = Modifier
                        .fillMaxWidth()
                        .heightIn(max = 420.dp)
                        .verticalScroll(rememberScrollState()),
                ) {
                    Text(
                        text = text.ifEmpty { stringResource(R.string.settings_diagnostics_empty) },
                        fontFamily = FontFamily.Monospace,
                        fontSize = 11.sp,
                    )
                }
                Spacer(modifier = Modifier.height(8.dp))
                if (identityKeyPair != null) {
                    TextButton(
                        enabled = !sending && text.isNotBlank(),
                        onClick = {
                            sending = true
                            uploadId = null
                            uploadFailed = false
                            DiagnosticsUploader.upload(identityKeyPair, text) { result ->
                                sending = false
                                result.onSuccess { uploadId = it.take(12) }
                                uploadFailed = result.isFailure
                            }
                        },
                    ) {
                        Text(
                            stringResource(
                                if (sending) {
                                    R.string.settings_diagnostics_sending
                                } else {
                                    R.string.settings_diagnostics_send
                                },
                            )
                        )
                    }
                    uploadId?.let { id ->
                        Text(
                            text = stringResource(R.string.settings_diagnostics_sent, id),
                            color = MaterialTheme.colorScheme.primary,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                    if (uploadFailed) {
                        Text(
                            text = stringResource(R.string.settings_diagnostics_send_failed),
                            color = MaterialTheme.colorScheme.error,
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                }
                Spacer(modifier = Modifier.height(8.dp))
                TextButton(onClick = {
                    DiagnosticsLog.clear()
                    text = DiagnosticsLog.snapshot()
                    copied = false
                }) {
                    Text(stringResource(R.string.settings_diagnostics_clear))
                }
            }
        },
        confirmButton = {
            TextButton(onClick = {
                clipboard.setText(AnnotatedString(text))
                copied = true
            }) {
                Text(
                    stringResource(
                        if (copied) {
                            R.string.settings_diagnostics_copied
                        } else {
                            R.string.settings_diagnostics_copy
                        },
                    )
                )
            }
        },
        dismissButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.settings_diagnostics_close))
            }
        },
    )
}
