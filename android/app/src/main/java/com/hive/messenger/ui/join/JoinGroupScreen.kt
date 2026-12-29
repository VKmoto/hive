package com.hive.messenger.ui.join

import android.util.Size
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.ImageProxy
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import com.google.zxing.BinaryBitmap
import com.google.zxing.ChecksumException
import com.google.zxing.DecodeHintType
import com.google.zxing.FormatException
import com.google.zxing.RGBLuminanceSource
import com.google.zxing.common.HybridBinarizer
import com.google.zxing.qrcode.QRCodeReader
import com.hive.messenger.R
import com.hive.messenger.core.Group
import com.hive.messenger.core.GroupInvite
import com.hive.messenger.core.GroupVault
import com.hive.messenger.core.JoinResult
import com.hive.messenger.core.DagEventInput
import com.hive.messenger.core.DagEventKind
import com.hive.messenger.core.DagStore
import com.hive.messenger.core.IdentityKeyPair
import com.hive.messenger.core.buildDagEvent
import com.hive.messenger.core.deriveGroupPeerId
import com.hive.messenger.core.membershipJoinPayloadFor
import com.hive.messenger.core.verifyInvite
import java.util.concurrent.Executors

/**
 * Причина ошибки входа (для отображения через строковые ресурсы — i18n).
 */
enum class JoinErrorKind {
    NoQr,
    WrongPassword,
    GroupFull,
    InviteExpired,
    Restricted,
    Failed,
}

/**
 * Состояние экрана входа по QR (spec §3, раздел A.4).
 *
 * Сканер QR-кода → парсинг [InviteQrContent] → ввод пароля → вход в группу.
 *
 * После входа сохраняет учётные данные (group_id, password, epoch)
 * в [GroupVault] — нужно для вывода ключа шифрования mesh-пакетов.
 */
class JoinGroupState(
    private val vault: GroupVault? = null,
    private val identityKeyPair: IdentityKeyPair? = null,
    private val dagStore: DagStore? = null,
    private val moderationLedger: com.hive.messenger.core.ModerationLedger? = null,
) {
    var invite by mutableStateOf<InviteQrContent?>(null)
    var password by mutableStateOf("")
    var error by mutableStateOf<JoinErrorKind?>(null)
    var joinedGroupId by mutableStateOf<String?>(null)

    /** Вход в группу по распарсенному QR + паролю. Возвращает код ошибки
     *  ([JoinErrorKind]) или null при успехе. */
    fun join(): JoinErrorKind? {
        val inv = invite
        if (inv == null) {
            error = JoinErrorKind.NoQr
            return JoinErrorKind.NoQr
        }
        val keyPair = identityKeyPair
        val dag = dagStore
        if (vault == null || keyPair == null || dag == null) {
            error = JoinErrorKind.Failed
            return error
        }
        val nowMillis = System.currentTimeMillis()
        val nowUnix = nowMillis / 1000
        if (nowUnix >= inv.expiresAt) {
            error = JoinErrorKind.InviteExpired
            return error
        }
        val inviteValid = try {
            verifyInvite(
                GroupInvite(
                    groupId = inv.groupId,
                    inviteToken = inv.inviteToken,
                    epoch = inv.epoch.toUInt(),
                    expiresAt = inv.expiresAt.toULong(),
                ),
                password,
                nowUnix.toULong(),
            )
        } catch (_: Exception) {
            false
        }
        if (!inviteValid) {
            error = JoinErrorKind.WrongPassword
            return error
        }
        val selfPeerId = try {
            deriveGroupPeerId(
                inv.groupId,
                com.hive.messenger.directByteBuffer(keyPair.publicKey),
            )
        } catch (_: Exception) {
            error = JoinErrorKind.Failed
            return error
        }
        val ledger = moderationLedger
        if (ledger == null) {
            error = JoinErrorKind.Failed
            return error
        }
        val restricted = try {
            ledger.bannedUntil(inv.groupId, selfPeerId, nowMillis.toULong()) != null ||
                ledger.mutedUntil(inv.groupId, selfPeerId, nowMillis.toULong()) != null
        } catch (_: Exception) {
            true
        }
        if (restricted) {
            error = JoinErrorKind.Restricted
            return error
        }
        try {
            // Создаём группу с введённым паролем и добавляем себя.
            // Синхронизация эпохи (этап 2, spec §7): вход по QR использует
            // эпоху из приглашения; при ротации ключа эпоха реплицируется
            // служебным сообщением group_key_rotate (см. ChatState.sendKeyRotate
            // и applyGroupKeyRotate). Состав группы — этап MLS (раздел 23.10).
            val group = Group(inv.groupId, password)
            // JoinResult — plain-enum без данных → в Kotlin enum class
            // (uniffi EnumTemplate: flat enum → enum class). Варианты в
            // SHOUTY_SNAKE_CASE (uniffi enum_variant_name → to_shouty_snake_case).
            when (group.join(selfPeerId, password)) {
                JoinResult.OK -> {
                    joinedGroupId = inv.groupId
                    error = null
                    // Сохраняем учётные данные для вывода ключа шифрования.
                    vault.save(inv.groupId, password, inv.epoch.toUInt())
                    // Новый участник подаёт подписанное join-событие с
                    // proof из QR; действующие участники примут его без
                    // голосования, проверив HMAC паролем группы и TTL.
                    val request = buildDagEvent(
                        DagEventInput(
                            groupId = inv.groupId,
                            kind = DagEventKind.JOIN,
                            author = selfPeerId,
                            lamport = 1uL,
                            parents = emptyList(),
                            payload = membershipJoinPayloadFor(
                                selfPeerId,
                                inv.expiresAt.toULong(),
                                inv.inviteToken,
                            ),
                            signingKey = keyPair.secretSigningKey,
                            signingKeyPq = keyPair.secretSigningKeyPq,
                        )
                    )
                    dag.insert(request)
                    return null
                }
                JoinResult.WRONG_PASSWORD -> {
                    error = JoinErrorKind.WrongPassword
                    return error
                }
                JoinResult.GROUP_FULL -> {
                    error = JoinErrorKind.GroupFull
                    return error
                }
            }
        } catch (e: Exception) {
            error = JoinErrorKind.Failed
            return error
        }
    }
}

@Composable
fun rememberJoinGroupState(
    vault: GroupVault? = null,
    identityKeyPair: IdentityKeyPair? = null,
    dagStore: DagStore? = null,
    moderationLedger: com.hive.messenger.core.ModerationLedger? = null,
): JoinGroupState {
    return remember(vault, identityKeyPair, dagStore, moderationLedger) {
        JoinGroupState(vault, identityKeyPair, dagStore, moderationLedger)
    }
}

/**
 * Экран входа по QR: камера + сканер + пароль.
 *
 * 1. Камера сканирует QR-код (ZXing).
 * 2. При обнаружении — парсит [InviteQrContent].
 * 3. Пользователь вводит пароль и нажимает «Войти».
 */
@Composable
fun JoinGroupScreen(
    state: JoinGroupState,
    onJoined: (String) -> Unit,
) {
    Column(
        modifier = Modifier
            .fillMaxSize()
            .verticalScroll(rememberScrollState())
            .padding(16.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        // Камера: PreviewView + ImageAnalysis для QR-декодирования.
        if (state.invite == null) {
            QrScannerView(
                onQrDetected = { text ->
                    try {
                        state.invite = parseInviteQr(text)
                        state.error = null
                    } catch (_: Exception) {
                        state.error = JoinErrorKind.Failed
                    }
                },
                modifier = Modifier
                    .fillMaxWidth()
                    .height(300.dp),
            )
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = stringResource(R.string.join_group_scan_hint),
                style = MaterialTheme.typography.bodyMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(modifier = Modifier.height(16.dp))
        } else {
            // QR обнаружен — показываем данные и просим пароль.
            state.invite?.let { inv ->
                Text(
                    text = stringResource(R.string.join_group_title),
                    style = MaterialTheme.typography.titleLarge,
                )
                Spacer(modifier = Modifier.height(8.dp))
                Text(
                    text = inv.groupId,
                    style = MaterialTheme.typography.bodyMedium,
                )
                Spacer(modifier = Modifier.height(16.dp))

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
                        if (state.join() == null) {
                            onJoined(state.joinedGroupId ?: "")
                        }
                    },
                    enabled = state.password.isNotBlank(),
                ) {
                    Text(stringResource(R.string.enter_password_button))
                }
            }
        }

        state.error?.let { err ->
            Spacer(modifier = Modifier.height(8.dp))
            Text(
                text = stringResource(
                    when (err) {
                        JoinErrorKind.NoQr -> R.string.join_group_no_qr
                        JoinErrorKind.WrongPassword -> R.string.join_group_wrong_password
                        JoinErrorKind.GroupFull -> R.string.join_group_full
                JoinErrorKind.InviteExpired -> R.string.join_group_invite_expired
                JoinErrorKind.Restricted -> R.string.join_group_moderation_restricted
                JoinErrorKind.Failed -> R.string.join_group_failed
                    }
                ),
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodyMedium,
            )
        }

        state.joinedGroupId?.let { groupId ->
            Spacer(modifier = Modifier.height(16.dp))
            Text(
                text = "${stringResource(R.string.join_group_joined)}: $groupId",
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.primary,
            )
        }
    }
}

/**
 * Превью камеры + анализ кадров для QR-декодирования (ZXing).
 *
 * CameraX: Preview (для отображения) + ImageAnalysis (для ZXing).
 * При обнаружении QR-кода вызывает [onQrDetected] с текстом.
 */
@Composable
private fun QrScannerView(
    onQrDetected: (String) -> Unit,
    modifier: Modifier = Modifier,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val previewView = remember { PreviewView(context) }
    val executor = remember { Executors.newSingleThreadExecutor() }

    AndroidView(
        factory = { ctx ->
            previewView
        },
        modifier = modifier,
    )

    DisposableEffect(lifecycleOwner) {
        val cameraProviderFuture = ProcessCameraProvider.getInstance(context)
        cameraProviderFuture.addListener({
            val cameraProvider = cameraProviderFuture.get()

            val preview = Preview.Builder().build().apply {
                setSurfaceProvider(previewView.surfaceProvider)
            }

            val imageAnalysis = ImageAnalysis.Builder()
                .setTargetResolution(Size(1280, 720))
                .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                .build()
                .also { analysis ->
                    analysis.setAnalyzer(executor) { imageProxy ->
                        processImageProxy(imageProxy, onQrDetected)
                    }
                }

            try {
                cameraProvider.unbindAll()
                cameraProvider.bindToLifecycle(
                    lifecycleOwner,
                    CameraSelector.DEFAULT_BACK_CAMERA,
                    preview,
                    imageAnalysis,
                )
            } catch (_: Exception) {
                // Camera not available or permission denied.
            }
        }, ContextCompat.getMainExecutor(context))

        onDispose {
            executor.shutdown()
        }
    }
}

/**
 * Декодирует QR-код из кадра камеры через ZXing.
 *
 * @param imageProxy Кадр от CameraX.
 * @param onQrDetected Callback при успешном декодировании.
 */
private fun processImageProxy(
    imageProxy: ImageProxy,
    onQrDetected: (String) -> Unit,
) {
    try {
        val buffer = imageProxy.planes[0].buffer
        val bytes = ByteArray(buffer.remaining()).apply { buffer.get(this) }
        val width = imageProxy.width
        val height = imageProxy.height
        val pixels = IntArray(width * height)

        // Преобразуем YUV_420_888 в RGB (упрощённо: берём только Y-канал).
        // Для полноценного RGB нужно обрабатывать U/V, но для QR-кодов
        // достаточно яркостного канала (ZXing RGBLuminanceSource).
        buffer.rewind()
        for (i in bytes.indices) {
            val gray = bytes[i].toInt() and 0xFF
            pixels[i] = (0xFF shl 24) or (gray shl 16) or (gray shl 8) or gray
        }

        val source = RGBLuminanceSource(width, height, pixels)
        val binaryBitmap = BinaryBitmap(HybridBinarizer(source))
        val reader = QRCodeReader()

        val result = reader.decode(
            binaryBitmap,
            mapOf(DecodeHintType.TRY_HARDER to true),
        )
        onQrDetected(result.text)
    } catch (_: ChecksumException) {
        // Не QR-код или повреждён — игнорируем.
    } catch (_: FormatException) {
        // Формат не распознан.
    } catch (_: Exception) {
        // Прочие ошибки — игнорируем.
    } finally {
        imageProxy.close()
    }
}
