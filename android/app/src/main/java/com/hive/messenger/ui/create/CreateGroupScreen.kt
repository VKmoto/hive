package com.hive.messenger.ui.create

import androidx.compose.foundation.Canvas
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
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.core.Group
import com.hive.messenger.core.QrMatrix
import com.hive.messenger.core.createInvite
import com.hive.messenger.core.generateInviteQr

/**
 * Состояние экрана создания группы (этап 1, spec §11).
 *
 * Создаёт [Group] с паролем, генерирует [QrMatrix] для входа.
 * QR-матрица рендерится на Canvas (без PNG-кодирования).
 */
class CreateGroupState {
    var groupName by mutableStateOf("")
    var password by mutableStateOf("")
    var qrMatrix by mutableStateOf<QrMatrix?>(null)
    var error by mutableStateOf<String?>(null)

    /** Создаёт группу и генерирует QR. */
    fun create() {
        val name = groupName.trim()
        val pwd = password.trim()
        if (name.isEmpty() || pwd.isEmpty()) {
            error = "Name and password are required"
            return
        }
        try {
            val group = Group(name, pwd)
            val invite = createInvite(group.groupId(), group.epoch())
            qrMatrix = generateInviteQr(invite)
            error = null
        } catch (e: Exception) {
            error = e.message ?: "Failed to create group"
        }
    }

    fun reset() {
        groupName = ""
        password = ""
        qrMatrix = null
        error = null
    }
}

@Composable
fun rememberCreateGroupState(): CreateGroupState {
    return remember { CreateGroupState() }
}

/**
 * Экран создания группы: поля ввода + кнопка «Создать» + QR-код.
 */
@Composable
fun CreateGroupScreen(state: CreateGroupState) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        Text(
            text = stringResource(R.string.create_group_button),
            style = MaterialTheme.typography.headlineSmall,
            modifier = Modifier.padding(bottom = 16.dp),
        )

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
        )
        Spacer(modifier = Modifier.height(16.dp))

        Button(
            onClick = state::create,
            enabled = state.groupName.isNotBlank() && state.password.isNotBlank(),
        ) {
            Text(stringResource(R.string.create_group_confirm))
        }

        state.error?.let { err ->
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = err,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodySmall,
            )
        }

        state.qrMatrix?.let { matrix ->
            Spacer(modifier = Modifier.height(24.dp))
            QrCodeView(matrix = matrix, size = 200.dp)
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = "Scan to join",
                style = MaterialTheme.typography.bodyMedium,
            )
        }
    }
}

/**
 * Отрисовка QR-матрицы на Canvas: каждый модуль — квадрат.
 *
 * [QrMatrix.modules] — булев массив (row-major), true = тёмный модуль.
 * РазмерCanvas = [size] × [size], модуль = size / width.
 */
@Composable
fun QrCodeView(
    matrix: QrMatrix,
    size: androidx.compose.ui.unit.Dp,
) {
    val width = matrix.width.toInt()
    if (width <= 0) return

    Canvas(
        modifier = Modifier
            .size(size)
            .padding(4.dp),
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