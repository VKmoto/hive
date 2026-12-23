package com.hive.messenger.ui.create

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.core.Group
import com.hive.messenger.core.GroupVault
import com.hive.messenger.core.QrMatrix
import com.hive.messenger.core.createInvite
import com.hive.messenger.core.generateGroupEpochSecret
import com.hive.messenger.core.generateInviteQr

/**
 * Причина отказа создания группы (для отображения через строковые
 * ресурсы — i18n, AGENTS.md §2).
 */
enum class CreateGroupError {
    MissingFields,
    Failed,
}

/**
 * Состояние экрана создания группы (этап 1, spec §11).
 *
 * Создаёт [Group] с паролем и генерирует [QrMatrix] для входа.
 * QR-матрица рендерится на Canvas (без PNG-кодирования, DESIGN.md §5).
 *
 * После создания сохраняет учётные данные (group_id, password, epoch)
 * в [GroupVault] — нужно для вывода ключа шифрования mesh-пакетов.
 */
class CreateGroupState(
    private val vault: GroupVault? = null,
) {
    var groupName by mutableStateOf("")
    var password by mutableStateOf("")
    var qrMatrix by mutableStateOf<QrMatrix?>(null)
    var error by mutableStateOf<CreateGroupError?>(null)

    /** Создаёт группу и генерирует QR. */
    fun create() {
        val name = groupName.trim()
        val pwd = password.trim()
        if (name.isEmpty() || pwd.isEmpty()) {
            error = CreateGroupError.MissingFields
            return
        }
        try {
            val group = Group(name, pwd)
            val invite = createInvite(group.groupId(), group.epoch())
            qrMatrix = generateInviteQr(invite)
            error = null
            // Сохраняем учётные данные для вывода ключа шифрования.
            vault?.save(group.groupId(), pwd, group.epoch().toUInt())
            // PQ-ротация (этап B): генерируем секрет эпохи и сохраняем в vault.
            // Секрет доставляется участникам при первой ротации (звезда) или
            // при входе нового участника (через existing members).
            try {
                val epochSecret = generateGroupEpochSecret()
                vault?.setPqSecret(group.groupId(), java.nio.ByteBuffer.wrap(epochSecret))
            } catch (_: Exception) {
                // Ошибка генерации PQ-секрета: группа остаётся на классическом
                // ключе (старый путь). PQ-ротация будет доступна позже.
            }
        } catch (e: Exception) {
            error = CreateGroupError.Failed
        }
    }
}

@Composable
fun rememberCreateGroupState(vault: GroupVault? = null): CreateGroupState {
    return remember(vault) { CreateGroupState(vault) }
}

/**
 * Экран создания группы: поля ввода + кнопка «Создать» + QR-код.
 * DESIGN.md §5: экран входа / создания группы — QR + пароль.
 */
@Composable
fun CreateGroupScreen(state: CreateGroupState) {
    val haptic = LocalHapticFeedback.current
    Column(
        modifier = Modifier
            .fillMaxSize()
            .imePadding()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        OutlinedTextField(
            value = state.groupName,
            onValueChange = { state.groupName = it },
            label = { Text(stringResource(R.string.group_name_hint)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
        )
        Spacer(modifier = Modifier.height(8.dp))

        OutlinedTextField(
            value = state.password,
            onValueChange = { state.password = it },
            label = { Text(stringResource(R.string.group_password_hint)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
        )
        Spacer(modifier = Modifier.height(16.dp))

        Button(
            onClick = {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                state.create()
            },
            enabled = state.groupName.isNotBlank() && state.password.isNotBlank(),
        ) {
            Text(stringResource(R.string.create_group_confirm))
        }

        state.error?.let { err ->
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = stringResource(
                    when (err) {
                        CreateGroupError.MissingFields -> R.string.create_group_fields_required
                        CreateGroupError.Failed -> R.string.create_group_failed
                    }
                ),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodyMedium,
            )
        }

        state.qrMatrix?.let { matrix ->
            Spacer(modifier = Modifier.height(24.dp))
            QrCodeView(matrix = matrix, size = 200.dp)
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = stringResource(R.string.scan_to_join),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}

/**
 * Отрисовка QR-матрицы на Canvas: каждый модуль — квадрат
 * (DESIGN.md §5: клиент отрисовывает матрицу на Canvas).
 *
 * [QrMatrix.modules] — булев массив (row-major), true = тёмный модуль.
 */
@Composable
fun QrCodeView(
    matrix: QrMatrix,
    size: Dp,
) {
    val width = matrix.width.toInt()
    if (width <= 0) return

    Canvas(
        modifier = Modifier.size(size),
    ) {
        val moduleSize = this.size.width / width
        for (row in 0 until width) {
            for (col in 0 until width) {
                val idx = row * width + col
                if (idx < matrix.modules.size && matrix.modules[idx]) {
                    drawRect(
                        color = Color.Black,
                        topLeft = Offset(col * moduleSize, row * moduleSize),
                        size = Size(moduleSize, moduleSize),
                    )
                }
            }
        }
    }
}
