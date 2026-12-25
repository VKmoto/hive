package com.hive.messenger.ui.create

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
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
import com.hive.messenger.core.DagEventInput
import com.hive.messenger.core.DagEventKind
import com.hive.messenger.core.DagStore
import com.hive.messenger.core.IdentityKeyPair
import com.hive.messenger.core.buildDagEvent
import com.hive.messenger.core.createInvite
import com.hive.messenger.core.deriveGroupPeerId
import com.hive.messenger.core.generateGroupEpochSecret
import com.hive.messenger.core.generateInviteQr
import com.hive.messenger.core.membershipGenesisPayloadFor

/**
 * Причина отказа создания группы (для отображения через строковые
 * ресурсы — i18n, AGENTS.md §2).
 */
enum class CreateGroupError {
    MissingFields,
    Failed,
}

@Composable
private fun groupFieldColors() = OutlinedTextFieldDefaults.colors(
    focusedTextColor = MaterialTheme.colorScheme.onSurface,
    unfocusedTextColor = MaterialTheme.colorScheme.onSurface,
    focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
    unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
    focusedBorderColor = MaterialTheme.colorScheme.primary,
    unfocusedBorderColor = MaterialTheme.colorScheme.primary.copy(alpha = 0.78f),
    focusedLabelColor = MaterialTheme.colorScheme.primary,
    unfocusedLabelColor = MaterialTheme.colorScheme.onSurfaceVariant,
    cursorColor = MaterialTheme.colorScheme.primary,
)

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
    private val identityKeyPair: IdentityKeyPair? = null,
    private val dagStore: DagStore? = null,
) {
    var groupName by mutableStateOf("")
    var password by mutableStateOf("")
    var qrMatrix by mutableStateOf<QrMatrix?>(null)
    var error by mutableStateOf<CreateGroupError?>(null)
    var createdGroupId by mutableStateOf<String?>(null)

    /** Создаёт группу и генерирует QR. */
    fun create() {
        val name = groupName.trim()
        val pwd = password.trim()
        if (name.isEmpty() || pwd.isEmpty()) {
            error = CreateGroupError.MissingFields
            return
        }
        val keyPair = identityKeyPair
        val dag = dagStore
        if (vault == null || keyPair == null || dag == null) {
            error = CreateGroupError.Failed
            return
        }
        try {
            val group = Group(name, pwd)
            val groupId = group.groupId()
            val selfPeerId = deriveGroupPeerId(
                groupId,
                com.hive.messenger.directByteBuffer(keyPair.publicKey),
            )
            val invite = createInvite(
                group.groupId(),
                group.epoch(),
                pwd,
                (System.currentTimeMillis() / 1000).toULong(),
            )
            qrMatrix = generateInviteQr(invite)
            error = null
            // Сохраняем учётные данные для вывода ключа шифрования.
            vault.save(groupId, pwd, group.epoch().toUInt())
            // PQ-ротация (этап B): генерируем секрет эпохи и сохраняем в vault.
            // Секрет доставляется участникам при первой ротации (звезда) или
            // при входе нового участника (через existing members).
            try {
                val epochSecret = generateGroupEpochSecret()
                vault.setPqSecret(groupId, com.hive.messenger.directByteBuffer(epochSecret))
            } catch (_: Exception) {
                // Ошибка генерации PQ-секрета: группа остаётся на классическом
                // ключе (старый путь). PQ-ротация будет доступна позже.
            }
            // Genesis membership: создатель закладывает состав собственным
            // подписанным Join. Без этого membership-лог не может стартовать.
            val genesis = buildDagEvent(
                DagEventInput(
                    groupId = groupId,
                    kind = DagEventKind.JOIN,
                    author = selfPeerId,
                    lamport = 1uL,
                    parents = emptyList(),
                    payload = membershipGenesisPayloadFor(
                        selfPeerId,
                        invite.expiresAt,
                        invite.inviteToken,
                    ),
                    signingKey = keyPair.secretSigningKey,
                    signingKeyPq = keyPair.secretSigningKeyPq,
                )
            )
            dag.insert(genesis)
            createdGroupId = groupId
            error = null
        } catch (e: Exception) {
            error = CreateGroupError.Failed
        }
    }
}

@Composable
fun rememberCreateGroupState(
    vault: GroupVault? = null,
    identityKeyPair: IdentityKeyPair? = null,
    dagStore: DagStore? = null,
): CreateGroupState {
    return remember(vault, identityKeyPair, dagStore) {
        CreateGroupState(vault, identityKeyPair, dagStore)
    }
}

/**
 * Экран создания группы: поля ввода + кнопка «Создать» + QR-код.
 * DESIGN.md §5: экран входа / создания группы — QR + пароль.
 */
@Composable
fun CreateGroupScreen(state: CreateGroupState, onCreated: (String) -> Unit = {}) {
    val haptic = LocalHapticFeedback.current
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = stringResource(R.string.group_name_hint),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 4.dp),
        )
        Spacer(modifier = Modifier.height(4.dp))
        OutlinedTextField(
            value = state.groupName,
            onValueChange = { state.groupName = it },
            placeholder = { Text(stringResource(R.string.group_name_hint)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            shape = androidx.compose.foundation.shape.RoundedCornerShape(18.dp),
            colors = groupFieldColors(),
        )
        Spacer(modifier = Modifier.height(12.dp))

        Text(
            text = stringResource(R.string.group_password_hint),
            style = MaterialTheme.typography.bodyMedium,
            color = MaterialTheme.colorScheme.onSurface,
            modifier = Modifier
                .fillMaxWidth()
                .padding(start = 4.dp),
        )
        Spacer(modifier = Modifier.height(4.dp))
        OutlinedTextField(
            value = state.password,
            onValueChange = { state.password = it },
            placeholder = { Text(stringResource(R.string.group_password_hint)) },
            modifier = Modifier.fillMaxWidth(),
            singleLine = true,
            visualTransformation = PasswordVisualTransformation(),
            keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
            shape = androidx.compose.foundation.shape.RoundedCornerShape(18.dp),
            colors = groupFieldColors(),
        )
        Spacer(modifier = Modifier.height(16.dp))

        Button(
            onClick = {
                haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                state.create()
                state.createdGroupId?.let(onCreated)
            },
            modifier = Modifier.fillMaxWidth(),
            shape = androidx.compose.foundation.shape.RoundedCornerShape(14.dp),
            colors = ButtonDefaults.buttonColors(
                containerColor = MaterialTheme.colorScheme.primary,
                contentColor = MaterialTheme.colorScheme.onPrimary,
                disabledContainerColor = MaterialTheme.colorScheme.primary.copy(alpha = 0.55f),
                disabledContentColor = MaterialTheme.colorScheme.onPrimary.copy(alpha = 0.90f),
            ),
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
            Text(
                text = stringResource(R.string.scan_to_join_expires),
                style = MaterialTheme.typography.bodySmall,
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
