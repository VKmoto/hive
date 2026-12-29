package com.hive.messenger.ui.chat

import android.graphics.BitmapFactory
import android.graphics.Bitmap
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.media.MediaPlayer
import android.view.SurfaceHolder
import android.view.SurfaceView
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items as gridItems
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.AttachFile
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.EmojiEmotions
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material.icons.filled.Videocam
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.viewinterop.AndroidView
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.hive.messenger.R
import com.hive.messenger.ProfileStore
import com.hive.messenger.audio.VoiceRecorder
import com.hive.messenger.core.Direction
import com.hive.messenger.core.DropEvent
import com.hive.messenger.core.DeliveryStatus
import com.hive.messenger.core.GroupVault
import com.hive.messenger.core.Message
import com.hive.messenger.core.MessageType
import com.hive.messenger.core.PersistentOutbox
import com.hive.messenger.diagnostics.DiagLog
import com.hive.messenger.core.Dedup
import com.hive.messenger.core.Priority
import com.hive.messenger.core.Storage
import com.hive.messenger.core.StoredMessage
import com.hive.messenger.core.Route
import com.hive.messenger.core.TransportAvailability
import com.hive.messenger.core.buildDeliveryAckMessage
import com.hive.messenger.core.buildDirectMessage
import com.hive.messenger.core.buildFileMessage
import com.hive.messenger.core.buildGroupKeyRotatePayload
import com.hive.messenger.core.buildPhotoMessage
import com.hive.messenger.core.buildReactionMessage
import com.hive.messenger.core.buildVideoMessage
import com.hive.messenger.core.decryptMessagePayload
import com.hive.messenger.core.decodeMessage
import com.hive.messenger.core.decodeVoiceNote
import com.hive.messenger.core.deriveDmKeyEcdhPair
import com.hive.messenger.core.deriveDmKeyHybridPair
import com.hive.messenger.core.deriveSharedSecret
import com.hive.messenger.core.deriveGroupPeerId
import com.hive.messenger.dmAddress
import com.hive.messenger.parseDmAddress
import com.hive.messenger.core.deliveryAckAckedId
import com.hive.messenger.core.deliveryAckIsRead
import com.hive.messenger.core.parseReaction
import com.hive.messenger.core.ReactionData
import com.hive.messenger.core.DirectMessageStore
import com.hive.messenger.core.DeliveryRegistry
import com.hive.messenger.core.AckKind
import com.hive.messenger.core.IdentityStore
import com.hive.messenger.core.IdentityBlobs
import com.hive.messenger.core.PeerPublicKeys
import com.hive.messenger.core.PublicKeys
import com.hive.messenger.core.ParsedPublicKeyExchange
import com.hive.messenger.core.IdentityKeyPair
import com.hive.messenger.core.buildPublicKeyExchangePayloadV2
import com.hive.messenger.core.parsePublicKeyExchange
import com.hive.messenger.core.parseVideoPayload
import com.hive.messenger.core.DagStore
import com.hive.messenger.core.DagEvent
import com.hive.messenger.core.DagEventInput
import com.hive.messenger.core.DagEventKind
import com.hive.messenger.core.DagManifest
import com.hive.messenger.core.MembershipLog
import com.hive.messenger.core.ModerationLedger
import com.hive.messenger.core.ModerationAction
import com.hive.messenger.core.ModerationRequestPayload
import com.hive.messenger.core.encodeModerationRequestPayload
import com.hive.messenger.core.ModerationVotePayload
import com.hive.messenger.core.encodeModerationVotePayload
import com.hive.messenger.core.ModerationMutePayload
import com.hive.messenger.core.ModerationBanPayload
import com.hive.messenger.core.encodeModerationMutePayload
import com.hive.messenger.core.encodeModerationBanPayload
import com.hive.messenger.core.SenderKeysStore
import com.hive.messenger.core.SenderKeyDistributionInput
import com.hive.messenger.core.SenderMessageContext
import com.hive.messenger.core.EncryptSenderMessageInput
import com.hive.messenger.core.DecryptSenderMessageInput
import com.hive.messenger.core.QrMatrix
import com.hive.messenger.core.createInvite
import com.hive.messenger.core.generateInviteQr
import com.hive.messenger.ui.create.QrCodeView
import com.hive.messenger.core.buildDagEvent
import com.hive.messenger.core.buildSignedDagSyncMessage
import com.hive.messenger.core.buildSenderKeyDistributionMessage
import com.hive.messenger.core.decodeMembershipPayload
import com.hive.messenger.core.decodeMembershipVotePayload
import com.hive.messenger.core.membershipPayloadFor
import com.hive.messenger.core.membershipVotePayloadFor
import com.hive.messenger.core.missingEvents
import com.hive.messenger.core.verifyDagSyncSignature
import com.hive.messenger.core.generateSenderKey
import com.hive.messenger.core.parseSenderKeyDistribution
import com.hive.messenger.core.wrapSenderKeyForMember
import com.hive.messenger.core.unwrapSenderKeyForMember
import com.hive.messenger.core.encryptSenderMessage
import com.hive.messenger.core.decryptSenderMessage
import com.hive.messenger.core.parseDagSync
import com.hive.messenger.core.verifyDagEvent
import com.hive.messenger.core.encodeMessage
import com.hive.messenger.core.encodeVoiceNote
import com.hive.messenger.core.encryptMessagePayload
import com.hive.messenger.core.mlKemEncapsulate
import com.hive.messenger.core.mlKemDecapsulate
import com.hive.messenger.core.parseGroupKeyRotatePayload
import com.hive.messenger.core.route
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import com.hive.messenger.ui.video.VideoCaptureScreen
import com.hive.messenger.ui.video.MemoryMediaDataSource
import com.hive.messenger.transport.Transport
import com.hive.messenger.transport.TransportMode
import com.hive.messenger.transport.effectiveAvailability
import com.hive.messenger.transport.TransportStatus
import com.hive.messenger.ui.components.TransportModeSelector
import androidx.compose.foundation.Image
import android.widget.Toast
import java.io.ByteArrayOutputStream

private const val MAX_PHOTO_SOURCE_TOTAL_BYTES = 50 * 1024 * 1024
private const val PHOTO_COMPRESS_THRESHOLD_BYTES = 1_500_000
private const val MAX_PHOTO_OUTPUT_BYTES = 840_000

private data class PendingPhoto(val bytes: ByteArray, val originalBytes: Int)

/** Ожидающее membership-предложение для UI: подписанное событие DAG и
 *  подсчитанные по явным Vote-событиям голоса действующих участников. */
data class MembershipProposalView(
    val eventId: String,
    val kind: DagEventKind,
    val targetPeerId: String,
    val author: String,
    val approvals: Int,
    val rejections: Int,
    val required: Int,
    val selfVote: Boolean?,
    val canVote: Boolean,
)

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
    private val wifiTransport: Transport?,
    private val wssTransport: Transport?,
    private val transportModeProvider: () -> TransportMode = { TransportMode.AUTO },
    private val outbox: PersistentOutbox,
    private val dedup: Dedup,
    private val micPermissionGranted: () -> Boolean = { true },
    private val groupVault: GroupVault? = null,
    private val dmStore: DirectMessageStore? = null,
    private val cameraPermissionGranted: () -> Boolean = { true },
    private val identityStore: IdentityStore? = null,
    private val identityKeyPair: IdentityKeyPair? = null,
    private val deliveryRegistry: DeliveryRegistry? = null,
    private val dagStore: DagStore? = null,
    private val membershipLog: MembershipLog? = null,
    private val moderationLedger: ModerationLedger? = null,
    private val profileStore: ProfileStore? = null,
    private val senderKeysStore: SenderKeysStore? = null,
    private val keystoreEncrypt: (ByteArray) -> ByteArray = { it },
    private val keystoreDecrypt: (ByteArray) -> ByteArray = { it },
) {
    /** Group-scoped peer_id этого устройства: зависит от device public key и
     *  chatId (spec §26.2). Без ключей identity пустой — отправка fail-closed. */
    val selfPeerId: String = try {
        identityKeyPair?.let {
            deriveGroupPeerId(chatId, com.hive.messenger.directByteBuffer(it.publicKey))
        } ?: ""
    } catch (_: Exception) {
        ""
    }
    /** DM-адрес устройства — X25519 public key в hex, независим от группы. */
    val selfDmAddress: String = identityKeyPair?.let { dmAddress(it.publicKey) } ?: ""

    /** Один транспортный send в полёте: исключает повторное извлечение того
     *  же сообщения из общей очереди разными вызовами drain. */
    private val transportSendInFlight = java.util.concurrent.atomic.AtomicBoolean(false)
    private val transportRetryScheduled = java.util.concurrent.atomic.AtomicBoolean(false)
    private val transportCallbackHandler =
        android.os.Handler(android.os.Looper.getMainLooper())
    var selfMutedUntilSec by mutableStateOf<Long?>(null)
        private set
    var selfBannedUntilSec by mutableStateOf<Long?>(null)
        private set
    var moderationCaseIds by mutableStateOf<List<String>>(emptyList())
        private set
    @Volatile
    private var awaitingWssMailboxId: String? = null

    init {
        wssTransport?.setOnPublishAcknowledged { source, mailboxStored ->
            onWssPublishAcknowledged(source, mailboxStored)
        }
    }

    private fun onWssPublishAcknowledged(source: ByteArray, mailboxStored: Boolean) {
        val sourceId = try {
            decodeMessage(source).id
        } catch (_: Exception) {
            return
        }
        val id = awaitingWssMailboxId ?: return
        if (id != sourceId) return
        awaitingWssMailboxId = null
        if (!mailboxStored) return
        val now = System.currentTimeMillis() / 1000
        val expires = now + 72 * 60 * 60
        try {
            outbox.markHandedToMailbox(id, expires.toULong())
        } catch (_: Exception) {
            return
        }
        transportCallbackHandler.removeCallbacksAndMessages(null)
        transportRetryScheduled.set(false)
        transportSendInFlight.set(false)
        awaitingWssMailboxId = null
        DiagLog.i("RoyChat", "handed_to_mailbox id=${id.take(8)} ttl=72h")
        scheduleTransportRetry((expires - now).toLong())
    }

    private fun scheduleTransportRetry(delaySeconds: Long) {
        if (delaySeconds <= 0 || !transportRetryScheduled.compareAndSet(false, true)) return
        transportCallbackHandler.postDelayed({
            transportRetryScheduled.set(false)
            drain()
        }, delaySeconds * 1000L)
    }

    /**
     * Реальная доступность с учётом ручной политики. В MESH WSS маскируется,
     * в INTERNET маскируются BLE/Wi-Fi Direct; поэтому при недоступности
     * выбранного транспорта запись остаётся в очереди и не уходит тайно через
     * другой. AUTO сохраняет штатный приоритет route().
     */
    private fun availabilityForCurrentMode(): TransportAvailability {
        val effective = transportModeProvider().effectiveAvailability(
            ble = transport?.isRunning() == true,
            wifiDirect = wifiTransport?.isRunning() == true,
            internetWss = wssTransport?.isRunning() == true,
        )
        return TransportAvailability(
            ble = effective.ble,
            wifiDirect = effective.wifiDirect,
            wifiAware = false,
            // Любой участник с живой аутентифицированной WSS-сессией
            // автоматически является gateway (spec §5.2). Тумблера нет;
            // ручная политика MESH/INTERNET уже применена к internetWss.
            gateway = effective.internetWss,
            internetWss = effective.internetWss,
        )
    }

    /** Уведомление о приёме DM (id, sender): DmState обновляет открытую
     *  ленту. Устанавливается MainActivity; null, если DM-UI не активен. */
    var dmListener: ((dmId: String, sender: String) -> Unit)? = null
    /** Локальный личный бан DM: ключ — DM-адрес партнёра. */
    var isDmPeerBlocked: ((peer: String) -> Boolean)? = null
    /** Ответ Accept/Decline на ранее выданное DM-приглашение. Вызывается
     *  после pairwise-расшифровки; возвращает true только при валидной сессии. */
    var pluginInviteControlHandler: ((peer: String, sessionId: String, pluginId: String, accept: Boolean) -> Boolean)? = null
    var pluginDataHandler: ((messageId: String, peer: String, sessionId: String, pluginId: String, applicationType: String, payload: ByteArray) -> Boolean)? = null

    val messages = mutableStateOf(storage.list(chatId, 200u))
    // Реакции на сообщения (spec §15.9): message_id → (peer_id → emoji).
    // Внутреннее состояние UI; входящие реакции обрабатываются в onIncoming,
    // исходящие — при отправке (sendReaction).
    val reactions = mutableStateOf<Map<String, Map<String, String>>>(emptyMap())
    // Состав группы (этап 17, spec §23.10): peer_id участников, выведенный
    // из membership-лога (join/leave/remove с кворумом majority). Обновляется
    // при приёме DAG-событий и при открытии чата.
    val members = mutableStateOf<List<String>>(emptyList())
    // Ожидающие membership-предложения и явные голоса по ним (этап 17).
    val membershipProposals = mutableStateOf<List<MembershipProposalView>>(emptyList())
    /** Свежий 10-минутный QR действующего участника (invite доказывается HMAC). */
    var inviteQr by mutableStateOf<QrMatrix?>(null)
        private set
    var draft by mutableStateOf("")
        private set

    // --- Шифрование Sender Keys (spec §23.10) ---

    private fun currentEpoch(): UInt? = try {
        groupVault?.get(chatId)?.epoch?.toUInt()
    } catch (_: Exception) {
        null
    }

    /** Читает sender key из SQLite и расшифровывает Keystore-обёртку. */
    private fun readSenderKey(sender: String, epoch: UInt): ByteArray? {
        val blob = try {
            senderKeysStore?.getSenderKey(chatId, sender, epoch)
        } catch (_: Exception) {
            null
        } ?: return null
        val key = try {
            keystoreDecrypt(blob)
        } catch (_: Exception) {
            return null
        }
        return key.takeIf { it.size == 32 }
    }

    private fun writeSenderKey(sender: String, epoch: UInt, key: ByteArray): Boolean {
        if (sender.isEmpty() || key.size != 32) return false
        val blob = try {
            keystoreEncrypt(key)
        } catch (_: Exception) {
            return false
        }
        return try {
            senderKeysStore?.saveSenderKey(
                chatId,
                sender,
                epoch,
                com.hive.messenger.directByteBuffer(blob),
            )
            true
        } catch (_: Exception) {
            false
        }
    }

    /** Кому из действующих участников мы уже отдали собственный sender key
     *  текущей эпохи (в памяти; после рестарта раздадим заново). */
    private var senderKeySharedWith: Set<String> = emptySet()
    private var senderKeySharedEpoch: UInt? = null

    /** Упаковывает собственный sender key под ML-KEM ключ получателя и
     *  кладёт подписанный SenderKeyDistribution в outbox (без drain). */
    private fun enqueueOwnSenderKeyForPeer(
        key: ByteArray,
        epoch: UInt,
        peer: String,
    ): Boolean {
        val keyPair = identityKeyPair ?: return false
        if (peer == selfPeerId || peer !in members.value) return false
        val peerKeys = try {
            identityStore?.getGroupPeerPublicKeys(chatId, peer)
        } catch (_: Exception) {
            null
        } ?: return false
        if (peerKeys.mlkemPublic.isEmpty()) return false
        return try {
            val encapsulated = mlKemEncapsulate(
                com.hive.messenger.directByteBuffer(peerKeys.mlkemPublic)
            )
            val wrapped = wrapSenderKeyForMember(
                com.hive.messenger.directByteBuffer(key),
                com.hive.messenger.directByteBuffer(encapsulated.sharedSecret),
                chatId,
                epoch,
                selfPeerId,
            )
            val message = buildSenderKeyDistributionMessage(
                SenderKeyDistributionInput(
                    id = nextMessageId(),
                    sender = selfPeerId,
                    recipient = peer,
                    groupId = chatId,
                    epoch = epoch,
                    senderPeerId = selfPeerId,
                    kemCiphertext = encapsulated.ciphertext,
                    wrappedSenderKey = wrapped,
                    signingKey = keyPair.secretSigningKey,
                    signingKeyPq = keyPair.secretSigningKeyPq,
                )
            )
            outbox.push(message)
            true
        } catch (_: Exception) {
            false
        }
    }

    private fun distributeOwnSenderKey(key: ByteArray, epoch: UInt) {
        if (selfPeerId.isEmpty() || selfPeerId !in members.value) return
        var sent = emptySet<String>()
        for (peer in members.value) {
            if (peer == selfPeerId) continue
            if (enqueueOwnSenderKeyForPeer(key, epoch, peer)) {
                sent = sent + peer
            }
        }
        senderKeySharedWith = sent
        senderKeySharedEpoch = epoch
        drain()
    }

    /** Возвращает собственный sender key эпохи. При первом обращении (Join)
     *  генерирует и сохраняет Keystore-зашифрованным, затем раздаёт
     *  действующим участникам. Без membership/ключа — null (fail-closed). */
    private fun ensureOwnSenderKey(epoch: UInt): ByteArray? {
        if (selfPeerId.isEmpty() || selfPeerId !in members.value) return null
        val existing = readSenderKey(selfPeerId, epoch)
        if (existing != null) {
            val activePeers = members.value.filter { it != selfPeerId }.toSet()
            if (senderKeySharedEpoch != epoch || !senderKeySharedWith.containsAll(activePeers)) {
                distributeOwnSenderKey(existing, epoch)
            }
            return existing
        }
        val generated = try {
            generateSenderKey()
        } catch (_: Exception) {
            return null
        }
        if (!writeSenderKey(selfPeerId, epoch, generated)) return null
        senderKeySharedWith = emptySet()
        senderKeySharedEpoch = null
        distributeOwnSenderKey(generated, epoch)
        return generated
    }

    private fun senderMessageContext(message: Message, epoch: UInt) =
        SenderMessageContext(
            groupId = chatId,
            epoch = epoch,
            messageId = message.id,
            senderPeerId = message.sender,
            recipient = message.recipient,
            messageType = message.messageType.name,
        )

    /** Сообщения пользователя требуют end-to-end DeliveryAck. Служебные
     *  (DAG_SYNC, key distribution, ACK, реакции) не ждут ACK и не должны
     *  бесконечно повторяться. */
    private fun requiresDeliveryAckType(type: MessageType): Boolean =
        type == MessageType.TEXT ||
            type == MessageType.VOICE ||
            type == MessageType.PHOTO ||
            type == MessageType.FILE ||
            type == MessageType.SHORT_VIDEO ||
            type == MessageType.DIRECT ||
            type == MessageType.PLUGIN_PEER

    private val senderProfileTypes = setOf(
        MessageType.TEXT,
        MessageType.VOICE,
        MessageType.PHOTO,
        MessageType.FILE,
        MessageType.SHORT_VIDEO,
    )

    private fun requiresDeliveryAck(message: Message): Boolean =
        requiresDeliveryAckType(message.messageType)

    /** Кто именно должен подтвердить доставку этого исходящего сообщения.
     *  DM — один партнёр; группа — все действующие участники, кроме себя.
     *  Для одиночной группы/служебных сообщений набор пуст — ACK не ждём. */
    private fun ackRequiredPeers(message: Message): Set<String> {
        // Чужое сообщение в outbox — только relay-копия: ACK идут оригинальному
        // отправителю, поэтому эта сторона не ждёт подтверждений для неё.
        if (message.sender != selfPeerId) return emptySet()
        if (message.messageType == MessageType.DIRECT) {
            return if (message.recipient.isEmpty()) emptySet() else setOf(message.recipient)
        }
        if (!requiresDeliveryAck(message)) return emptySet()
        return members.value.filter { it != selfPeerId }.toSet()
    }

    /** После выхода/удаления участника снимает его из ожиданий ACK для
     *  незавершённых групповых сообщений этого чата. Если ждать больше
     *  некого — удаляет сообщение из outbox; иначе продолжает ждать только
     *  оставшихся получателей. DM-требования не затрагивает. */
    private fun pruneDeliveryRequirements(activeMembers: Set<String>) {
        val registry = deliveryRegistry ?: return
        val stored = try {
            storage.list(chatId, 1000u)
        } catch (_: Exception) {
            return
        }
        val allowed = activeMembers.toList()
        for (message in stored) {
            if (message.direction != Direction.OUT) continue
            if (message.messageType == MessageType.DIRECT) continue
            if (!requiresDeliveryAckType(message.messageType)) continue
            val cleared = try {
                registry.pruneRequiredPeers(message.id, allowed)
            } catch (_: Exception) {
                false
            }
            if (cleared) {
                try {
                    outbox.removeSent(message.id)
                } catch (_: Exception) {
                    // Останется до следующего ACK/перезапуска.
                }
            }
        }
    }

    private fun shouldRelayMessage(message: Message): Boolean {
        val type = message.messageType
        return (type != MessageType.DIRECT && requiresDeliveryAckType(type)) ||
            type == MessageType.REACTION ||
            type == MessageType.DELIVERY_ACK
    }

    /** Передаёт уже аутентифицированный шифротекст дальше по mesh. Не шифруем
     *  повторно и не создаём новый message_id: dedup гарантирует, что каждый
     *  узел перешлёт такое сообщение не более одного раза. ACK тоже
     *  пересылаются, чтобы дойти до оригинального отправителя через несколько
     *  прыжков. */
    private fun relayAuthenticated(message: Message) {
        if (message.sender == selfPeerId || !shouldRelayMessage(message)) return
        enqueueRelay(message)
    }

    /** Opaque relay self-authenticated control: пересылаем только после успешной
     *  проверки/сохранения получателем. */
    private fun relayOpaque(message: Message) {
        if (message.sender == selfPeerId) return
        enqueueRelay(message)
    }

    private fun enqueueRelay(message: Message) {
        try {
            val dropped = outbox.push(message)
            if (dropped.isNotEmpty()) {
                dropNotice = dropped.first()
                DiagLog.w("RoyMesh", "relay queue dropped ${dropped.size} old record(s)")
            }
            DiagLog.i("RoyMesh", "relay ${message.messageType} id=${message.id.take(8)}")
        } catch (e: Exception) {
            DiagLog.w("RoyMesh", "relay queue failed ${e.javaClass.simpleName}")
            // Уже есть в outbox/БД недоступна: не зацикливаем, повторит сосед.
            return
        }
        drain()
    }

    /** Шифрует сообщение личным sender key и подписывает авторство Ed25519 +
     *  ML-DSA. Без ключа/ошибки AEAD или подписи — null (fail-closed). */
    private fun encryptForSend(message: Message): Message? {
        val epoch = currentEpoch() ?: return null
        if (selfPeerId.isEmpty() || message.sender != selfPeerId) return null
        val keyPair = identityKeyPair ?: return null
        val key = ensureOwnSenderKey(epoch) ?: return null
        return try {
                    val plaintext = if (message.messageType in senderProfileTypes) {
                        SenderNameEnvelope.wrap(message.payload, profileStore?.ownName().orEmpty())
                    } else {
                        message.payload
                    }
                    val packet = encryptSenderMessage(
                EncryptSenderMessageInput(
                    context = senderMessageContext(message, epoch),
                        plaintext = plaintext,
                    senderKey = key,
                    signingKey = keyPair.secretSigningKey,
                    signingKeyPq = keyPair.secretSigningKeyPq,
                )
            )
            message.copy(payload = packet, sizeBytes = packet.size.toULong())
        } catch (_: Exception) {
            null
        }
    }

    /** Проверяет подпись автора и дешифрует сообщение sender-ключом.
     *  Подпись проверяется ядром до расшифровки; пробуем сохранённые эпохи
     *  от текущей к ранним. Не-участник/ошибка → null. */
    private fun tryDecrypt(message: Message): Message? {
        val epoch = currentEpoch() ?: return null
        if (selfPeerId.isEmpty() || message.sender !in members.value) return null
        val signingKeyPair = identityKeyPair
        val ed25519Public: ByteArray
        val mldsaPublic: ByteArray
        if (message.sender == selfPeerId && signingKeyPair != null) {
            ed25519Public = signingKeyPair.publicSigningKey
            mldsaPublic = signingKeyPair.publicSigningKeyPq
        } else {
            val peerKeys = try {
                identityStore?.getGroupPeerPublicKeys(chatId, message.sender)
            } catch (_: Exception) {
                null
            } ?: return null
            ed25519Public = peerKeys.ed25519Public
            mldsaPublic = peerKeys.mldsaPublic
        }
        var candidate = epoch
        while (true) {
            val key = readSenderKey(message.sender, candidate)
            if (key != null) {
                try {
                    val plain = decryptSenderMessage(
                        DecryptSenderMessageInput(
                            context = senderMessageContext(message, candidate),
                            packet = message.payload,
                            senderKey = key,
                            ed25519Public = ed25519Public,
                            mldsaPublic = mldsaPublic,
                        )
                    )
                    val (senderName, payload) = SenderNameEnvelope.unwrap(plain)
                    if (senderName != null && message.sender != selfPeerId) {
                        profileStore?.savePeerName(
                            chatId,
                            message.sender,
                            dmAddressForMember(message.sender),
                            senderName,
                        )
                    }
                    return message.copy(payload = payload, sizeBytes = payload.size.toULong())
                } catch (_: Exception) {
                    // пробуем более раннюю сохранённую эпоху
                }
            }
            if (candidate == 0u) break
            candidate -= 1u
        }
        return null
    }

    /** Возвращает KEM-секрет пары (me, peer) из кэша [IdentityStore] или
     *  null, если пара ещё не установлена. Секрет хранится зашифрованным
     *  Keystore-ключом устройства (keystoreEncrypt/Decrypt — лямбды из
     *  MainActivity). */
    private fun cachedDmSharedSecret(me: String, peer: String): ByteArray? {
        val store = identityStore ?: return null
        val blob = try {
            store.getDmSharedSecret(me, peer)
        } catch (_: Exception) {
            null
        } ?: return null
        return try {
            keystoreDecrypt(blob)
        } catch (_: Exception) {
            null
        }
    }

    /** Сохраняет KEM-секрет пары (me, peer) в [IdentityStore] (зашифрованным
     *  Keystore-ключом устройства). */
    private fun saveDmSharedSecret(me: String, peer: String, pqSecret: ByteArray) {
        val store = identityStore ?: return
        try {
            store.saveDmSharedSecret(
                me,
                peer,
                com.hive.messenger.directByteBuffer(keystoreEncrypt(pqSecret)),
            )
        } catch (_: Exception) {
            // Ошибка сохранения: секрет не персистентен; при следующем
            // сообщении пара будет переустановлена (инкапсуляция повторится).
        }
    }

    /** Публичные ключи партнёра по DM-адресу (hex X25519 pk). Адрес обязан
     *  совпадать с ключом из хранилища — иначе fail-closed. */
    private fun dmPeerKeys(address: String): PeerPublicKeys? {
        val publicKey = parseDmAddress(address) ?: return null
        val keys = identityStore?.getDmPeerPublicKeys(
            com.hive.messenger.directByteBuffer(publicKey)
        ) ?: return null
        if (dmAddress(keys.x25519Public) != address) return null
        return keys
    }

    /** Выводит ключ пары из классического (X25519) и PQ (ML-KEM) секретов.
     *  Возвращает null, если входные секреты невалидны. */
    private fun derivePairKey(
        mySecret: ByteArray,
        peerKeys: PeerPublicKeys,
        pqSecret: ByteArray,
        peer: String,
    ): ByteArray? {
        val classical = try {
            deriveSharedSecret(
                com.hive.messenger.directByteBuffer(mySecret),
                com.hive.messenger.directByteBuffer(peerKeys.x25519Public),
            )
        } catch (_: Exception) {
            null
        } ?: return null
        val myPublic = identityKeyPair?.publicKey ?: return null
        return if (peerKeys.mlkemPublic.isEmpty()) {
            // Старый участник (обмен v1): только ECDH-ключ, без PQ.
            try {
                deriveDmKeyEcdhPair(
                    com.hive.messenger.directByteBuffer(classical),
                    com.hive.messenger.directByteBuffer(myPublic),
                    com.hive.messenger.directByteBuffer(peerKeys.x25519Public),
                )
            } catch (_: Exception) {
                null
            }
        } else {
            try {
                deriveDmKeyHybridPair(
                    com.hive.messenger.directByteBuffer(classical),
                    com.hive.messenger.directByteBuffer(pqSecret),
                    com.hive.messenger.directByteBuffer(myPublic),
                    com.hive.messenger.directByteBuffer(peerKeys.x25519Public),
                )
            } catch (_: Exception) {
                null
            }
        }
    }

    /** Устанавливает пару DM (me, peer): возвращает (ciphertext или null,
     *  ключ пары). null в паре — ключ уже установлен (кэш есть), ciphertext
     *  не нужен; при первой инкапсуляции ciphertext возвращается для кадра.
     *  null — пара не установлена (нет ключа партнёра). */
    private fun establishDmPair(
        mySecret: ByteArray,
        peerKeys: PeerPublicKeys,
        peer: String,
    ): Pair<ByteArray?, ByteArray>? {
        val myPublic = identityKeyPair?.publicKey ?: return null
        val cached = cachedDmSharedSecret(selfDmAddress, peer)
        if (cached != null) {
            val key = derivePairKey(mySecret, peerKeys, cached, peer) ?: return null
            return Pair(null, key)
        }
        // Пара ещё не установлена: инкапсуляция под ML-KEM-ключ партнёра.
        if (peerKeys.mlkemPublic.isEmpty()) {
            // Старый участник (обмен v1): чистый ECDH-ключ.
            val classical = try {
                deriveSharedSecret(
                    com.hive.messenger.directByteBuffer(mySecret),
                    com.hive.messenger.directByteBuffer(peerKeys.x25519Public),
                )
            } catch (_: Exception) {
                return null
            }
            val key = try {
                deriveDmKeyEcdhPair(
                    com.hive.messenger.directByteBuffer(classical),
                    com.hive.messenger.directByteBuffer(myPublic),
                    com.hive.messenger.directByteBuffer(peerKeys.x25519Public),
                )
            } catch (_: Exception) {
                return null
            }
            return Pair(null, key)
        }
        val enc = try {
            mlKemEncapsulate(com.hive.messenger.directByteBuffer(peerKeys.mlkemPublic))
        } catch (_: Exception) {
            return null
        }
        saveDmSharedSecret(selfDmAddress, peer, enc.sharedSecret)
        val key = derivePairKey(mySecret, peerKeys, enc.sharedSecret, peer) ?: return null
        return Pair(enc.ciphertext, key)
    }

    /** Гибридный ключ пары DM (этап B): классический X25519 + постквантовый
     *  ML-KEM (Signal-подход, «сигнальный» обмен ciphertext'ом).
     *
     *  Порядок установки пары:
     *  1. KEM-секрет уже есть в [IdentityStore] → берём из кэша.
     *  2. Нет кэша, но есть ML-KEM-публичный ключ партнёра → инкапсуляция
     *     ([mlKemEncapsulate]), сохраняем общий секрет, возвращаем его;
     *     ciphertext отправитель включает в кадр DM (флаг 1).
     *  3. Нет ни кэша, ни ключа партнёра (обмен ещё не прошёл) → null
     *     (DM не шифруется и не отправляется открытым текстом).
     *
     *  Для старого участника (обмен v1, без ML-KEM) используется чистый
     *  ECDH-ключ ([deriveDmKeyEcdhPair]) — обратная совместимость.
     *
     *  uniffi 0.33: Vec<u8> (возврат) → ByteArray; &[u8] (параметр) → ByteBuffer. */
    private fun pairKey(me: String, peer: String): ByteArray? {
        val mySecret = identityKeyPair?.secretKey ?: return null
        val peerKeys = try {
            dmPeerKeys(peer)
        } catch (_: Exception) {
            null
        } ?: return null
        // Ключ пары: гибридный (X25519 + ML-KEM) или чистый ECDH (старый
        // участник). При первой инкапсуляции возвращаем и ciphertext.
        val pair = establishDmPair(mySecret, peerKeys, peer) ?: return null
        return pair.second
    }

    /** Формирует кадр DM: [флаг:u8][ML-KEM ciphertext (1088 Б), если флаг=1]
     *  [AES-GCM пакет]. Флаг=1 — первый DM пары: получатель дешифрует
     *  ciphertext своим приватным ML-KEM ключом и сохраняет общий секрет
     *  (дальнейшие DM пары идут с флагом=0 — ключ уже установлен). */
    private fun encryptDm(message: Message): Message? {
        val peer = message.recipient
        val mySecret = identityKeyPair?.secretKey ?: return null
        val peerKeys = try {
            dmPeerKeys(peer)
        } catch (_: Exception) {
            null
        } ?: return null
        // Ключ пары: гибридный (X25519 + ML-KEM) или чистый ECDH (старый
        // участник). При первой инкапсуляции возвращаем и ciphertext.
        val pair = establishDmPair(mySecret, peerKeys, peer) ?: return null
        val (ct, key) = pair
        val dmPlaintext = if (message.messageType == MessageType.DIRECT) {
            SenderNameEnvelope.wrap(message.payload, profileStore?.ownName().orEmpty())
        } else {
            message.payload
        }
        val body = try {
            encryptMessagePayload(
                message.copy(payload = dmPlaintext, sizeBytes = dmPlaintext.size.toULong()),
                com.hive.messenger.directByteBuffer(key),
            )
        } catch (_: Exception) {
            return null
        }
        val frame = ByteArray(1 + (ct?.size ?: 0) + body.size)
        frame[0] = if (ct != null) 1 else 0
        var offset = 1
        if (ct != null) {
            ct.copyInto(frame, offset)
            offset += ct.size
        }
        body.copyInto(frame, offset)
        return Message(
            id = message.id,
            sender = message.sender,
            recipient = message.recipient,
            messageType = message.messageType,
            priority = message.priority,
            payload = frame,
            sizeBytes = frame.size.toULong(),
            forwardedFrom = message.forwardedFrom,
        )
    }

    /** Дешифрует DM из кадра [encryptDm]: флаг=1 → дешифрует ciphertext своим
     *  приватным ML-KEM ключом и сохраняет общий секрет пары; флаг=0 → берёт
     *  секрет из кэша. При ошибке (повреждение, чужой ключ) сообщение
     *  отбрасывается вызывающим кодом. */
    private fun tryDecryptDm(message: Message): Message? {
        val peer = message.sender
        val frame = message.payload
        if (frame.isEmpty()) return null
        val mySecret = identityKeyPair?.secretKey ?: return null
        val peerKeys = try {
            dmPeerKeys(peer)
        } catch (_: Exception) {
            null
        } ?: return null
        val hasKem = frame[0] == 1.toByte()
        // Ключ пары: гибридный (X25519 + ML-KEM) или чистый ECDH (старый
        // участник). При flag=1 дешифруем ciphertext и сохраняем секрет.
        val key: ByteArray
        if (hasKem) {
            if (frame.size < 1 + 1088 + 12 + 16) return null
            val ct = frame.copyOfRange(1, 1 + 1088)
            val secret = try {
                mlKemDecapsulate(
                    com.hive.messenger.directByteBuffer(identityKeyPair!!.secretKemSeed),
                    com.hive.messenger.directByteBuffer(ct),
                )
            } catch (_: Exception) {
                return null
            }
            saveDmSharedSecret(selfDmAddress, peer, secret)
            key = derivePairKey(mySecret, peerKeys, secret, peer) ?: return null
        } else {
            val secret = cachedDmSharedSecret(selfDmAddress, peer) ?: return null
            key = derivePairKey(mySecret, peerKeys, secret, peer) ?: return null
        }
        val bodyStart = if (hasKem) 1 + 1088 else 1
        val bodyPacket = frame.copyOfRange(bodyStart, frame.size)
        val plainPayload = try {
            decryptMessagePayload(
                com.hive.messenger.directByteBuffer(bodyPacket),
                message.id,
                com.hive.messenger.directByteBuffer(key),
            )
        } catch (_: Exception) {
            return null
        }
        val (senderName, payload) = SenderNameEnvelope.unwrap(plainPayload)
        if (senderName != null) {
            profileStore?.savePeerName(null, null, peer, senderName)
        }
        return message.copy(payload = payload, sizeBytes = payload.size.toULong())
    }

    /** Идёт ли запись голосовой заметки (для UI: кнопка «стоп»). */
    var recording by mutableStateOf(false)
        private set

    /** Длительность записи в секундах (для UI-индикатора). */
    var recordingSeconds by mutableStateOf(0)
        private set

    /** Можно ли записывать голос (есть ли разрешение RECORD_AUDIO). */
    val canRecord: Boolean
        get() = micPermissionGranted()

    /** Можно ли записывать видео (есть ли разрешение CAMERA). */
    val canCaptureVideo: Boolean
        get() = cameraPermissionGranted()

    private var activeRecorder: VoiceRecorder? = null
    private var recordingJob: kotlinx.coroutines.Job? = null

    /** Явное уведомление о drop_oldest (spec §5.1: молчаливое удаление
     *  запрещено). null, если удалений не было. */
    var dropNotice by mutableStateOf<DropEvent?>(null)
        private set

    /** Видео заблокировано: нет Wi-Fi Direct и gateway (spec §4.3). UI
     *  показывает диалог отмены вместо бесконечной очереди. */
    var videoBlocked by mutableStateOf(false)
        private set

    /** Открыт ли экран записи видео (spec §4.3). UI показывает
     *  [VideoCaptureScreen] поверх чата. */
    var capturingVideo by mutableStateOf(false)
        private set

    /** Открывает экран записи видео. */
    fun startVideoCapture() {
        capturingVideo = true
    }

    /** Скрывает экран записи видео. */
    fun stopVideoCapture() {
        capturingVideo = false
    }

    /** Скрывает диалог отмены видео (пользователь нажал «Отменить»). */
    fun dismissVideoBlocked() {
        videoBlocked = false
    }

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
        val queued = enqueue(
            Message(
                id = nextMessageId(),
                sender = selfPeerId,
                recipient = chatId,
                messageType = MessageType.TEXT,
                priority = Priority.HIGH,
                payload = payload,
                sizeBytes = payload.size.toULong(),
                forwardedFrom = null,
            )
        )
        if (queued) {
            draft = ""
        }
    }

    /** Кладёт готовое сообщение в очередь store-and-forward (spec §5.1),
     *  показывает явное уведомление о drop_oldest, добавляет в ленту и
     *  запускает drain. Возвращает false, если очередь отказала.
     *
     *  Перед постановкой в очередь сообщение шифруется ключом группы
     *  (spec §7), если ключ доступен. */
    private fun isAllowedToSend(): Boolean = try {
        moderationLedger?.canSend(
            chatId,
            selfPeerId,
            System.currentTimeMillis().toULong(),
        ) ?: true
    } catch (_: Exception) {
        false
    }

    fun refreshModerationStatus() {
        val now = System.currentTimeMillis().toULong()
        try {
            moderationLedger?.expireOverdue(now)
            moderationLedger?.openCaseIds(chatId, now).orEmpty().forEach { caseId ->
                moderationLedger?.fallbackToMajority(caseId, now)
                moderationLedger?.replaceAbsentJudge(caseId, members.value, now)
                moderationLedger?.extendJudgeTimeout(caseId, now)
            }
            selfMutedUntilSec = moderationLedger
                ?.mutedUntil(chatId, selfPeerId, now)?.toLong()
            selfBannedUntilSec = moderationLedger
                ?.bannedUntil(chatId, selfPeerId, now)?.toLong()
            moderationCaseIds = moderationLedger
                ?.openCaseIds(chatId, now).orEmpty()
            emitPendingModerationDecisions()
        } catch (_: Exception) {
            // При ошибке хранилища доступ не ослабляем: fail-closed ниже.
        }
    }

    private fun enqueue(message: Message): Boolean {
        if (requiresDeliveryAckType(message.messageType) && !isAllowedToSend()) return false
        val nowSec = System.currentTimeMillis() / 1000
        // Шифрование ключом группы (spec §7): payload заменяется зашифрованным
        // пакетом, метаданные (id, sender, recipient) остаются открытыми для
        // mesh-маршрутизации и дедупликации.
        val encrypted = encryptForSend(message) ?: return false
        val ackPeers = ackRequiredPeers(message)
        if (ackPeers.isNotEmpty()) {
            val registry = deliveryRegistry ?: return false
            try {
                registry.setRequiredPeers(message.id, ackPeers.toList())
            } catch (_: Exception) {
                return false
            }
        }
        // Очередь store-and-forward (spec §5.1): push с явными событиями
        // drop_oldest; молчаливое удаление запрещено. PersistentOutbox.push
        // может бросить исключение (uniffi Result → throws).
        var queueFailed = false
        val dropped = try {
            outbox.push(encrypted)
        } catch (_: Exception) {
            queueFailed = true
            emptyList()
        }
        val ownDropped = dropped.any { it.messageId == message.id }
        if (dropped.isNotEmpty()) {
            dropNotice = dropped.first()
        }
        val initialStatus = if (queueFailed || ownDropped) {
            DeliveryStatus.FAILED
        } else {
            DeliveryStatus.QUEUED
        }
        // Сообщение сразу в ленте (исходящее) — статус доставки появится
        // позже (этап 2: delivered_to). В ленту сохраняем ОРИГИНАЛ (открытый
        // payload), а не зашифрованный — UI показывает текст пользователю.
        storage.insert(message, Direction.OUT, chatId, nowSec.toULong(), initialStatus)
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
            deliveryStatus = initialStatus,
        )
        if (queueFailed || ownDropped) return false
        drain()
        return true
    }

    /** Криптографически случайный UUID исключает коллизии служебных и
     *  пользовательских сообщений, созданных в одну секунду. */
    private fun nextMessageId(): String =
        "msg-${System.currentTimeMillis()}-${java.util.UUID.randomUUID()}"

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
        enqueue(
            Message(
                id = nextMessageId(),
                sender = selfPeerId,
                recipient = chatId,
                messageType = MessageType.VOICE,
                priority = Priority.HIGH,
                payload = payload,
                sizeBytes = payload.size.toULong(),
                forwardedFrom = null,
            )
        )
    }

    /** Отправляет фото: ядро строит [MessageType.PHOTO] с приоритетом bulk
     *  (spec §4.2, §4.3) — маршрутизация Wi-Fi Direct/gateway/BLE в core.
     *  Возвращает false при пустом payload или ошибке ядра. */
    fun sendPhoto(payload: ByteArray, caption: String = ""): Boolean {
        if (payload.isEmpty()) return false
        val message = try {
            buildPhotoMessage(
                nextMessageId(),
                selfPeerId,
                chatId,
                packPhotoPayload(payload, caption.trim()),
            )
        } catch (_: Exception) {
            return false
        }
        return enqueue(message)
    }

    /** Несколько фото из одного выбора: каждое — отдельное сообщение,
     *  подпись идёт только к первому. */
    fun sendPhotos(payloads: List<ByteArray>, caption: String): Boolean {
        if (payloads.isEmpty()) return false
        val safeCaption = caption.trim().take(1000)
        var accepted = false
        payloads.forEachIndexed { index, payload ->
            if (sendPhoto(payload, if (index == 0) safeCaption else "")) accepted = true
        }
        return accepted
    }

    /** Отправляет файл: ядро строит [MessageType.FILE] с приоритетом bulk
     *  (spec §4.2). Возвращает false при пустом payload или ошибке ядра. */
    fun sendFile(payload: ByteArray): Boolean {
        if (payload.isEmpty()) return false
        val message = try {
            buildFileMessage(nextMessageId(), selfPeerId, chatId, payload)
        } catch (_: Exception) {
            return false
        }
        return enqueue(message)
    }

    /** Отправляет личное сообщение ([MessageType.DIRECT]) партнёру [peer].
     *  Ядро строит [buildDirectMessage]; payload шифруется ключом пары ECDH
     *  (spec §7: «доступ к чужим DM технически невозможен») и кладётся в
     *  очередь store-and-forward. Возвращает true при успешной постановке
     *  в очередь; false — при пустом payload, отсутствии ключа партнёра
     *  (ECDH невозможен) или ошибке. DM **никогда** не отправляется
     *  открытым текстом. */
    fun sendDm(peer: String, payload: ByteArray): Boolean =
        sendDmPayload(peer, payload, MessageType.DIRECT, nextMessageId())

    /** Видимое DM-сообщение плагина с id, уже сохранённым локальным DmState. */
    fun sendVisibleDm(peer: String, payload: ByteArray, id: String): Boolean =
        sendDmPayload(peer, payload, MessageType.DIRECT, id)

    /** DM-конверт плагина (в т.ч. первое приглашение). Использует тот же
     *  pairwise шифр/outbox/ACK, что обычный DM, но отдельный MessageType;
     *  id задаёт вызывающий DmState, чтобы локальная карточка и сетевое
     *  сообщение имели одинаковый идентификатор доставки. */
    fun sendPluginPeerDm(peer: String, payload: ByteArray, id: String): Boolean {
        if (!com.hive.messenger.plugin.PluginInviteDm.isValid(payload)) return false
        return sendDmPayload(peer, payload, MessageType.PLUGIN_PEER, id)
    }

    private fun sendDmPayload(
        peer: String,
        payload: ByteArray,
        type: MessageType,
        id: String,
    ): Boolean {
        if (isDmPeerBlocked?.invoke(peer) == true) return false
        if (payload.isEmpty()) return false
        val message = try {
            if (type == MessageType.DIRECT) {
                buildDirectMessage(id, selfDmAddress, peer, payload)
            } else {
                Message(
                    id = id,
                    sender = selfDmAddress,
                    recipient = peer,
                    messageType = type,
                    priority = Priority.HIGH,
                    payload = payload,
                    sizeBytes = payload.size.toULong(),
                    forwardedFrom = null,
                )
            }
        } catch (_: Exception) {
            return false
        }
        // DM шифруются ключом пары ECDH (не ключом группы) и идут через
        // очередь напрямую, минуя групповую ленту/Storage. Если ключ пары
        // недоступен (нет public key партнёра) — DM не отправляется.
        val encrypted = try {
            encryptDm(message) ?: return false
        } catch (_: Exception) {
            return false
        }
        try {
            val registry = deliveryRegistry ?: return false
            registry.setRequiredPeers(message.id, listOf(peer))
        } catch (_: Exception) {
            return false
        }
        var queueFailed = false
        val dropped = try {
            outbox.push(encrypted)
        } catch (_: Exception) {
            queueFailed = true
            emptyList()
        }
        if (dropped.isNotEmpty()) {
            dropNotice = dropped.first()
        }
        if (queueFailed || dropped.any { it.messageId == message.id }) {
            try {
                dmStore?.setDeliveryStatus(message.id, DeliveryStatus.FAILED)
            } catch (_: Exception) {
                // Локальная запись DM уже могла отсутствовать.
            }
            return false
        }
        drain()
        return true
    }

    /** Пытается отправить короткое видео (spec §4.3). Проверяет маршрут
     *  через ядро ([route]): если нет ни Wi-Fi Direct, ни gateway —
     *  [Route.VideoBlocked], и UI показывает диалог отмены вместо
     *  постановки в бесконечную очередь. Возвращает true, если видео
     *  поставлено в очередь; false — если заблокировано или ошибка. */
    fun sendVideo(payload: ByteArray, durationMs: Long): Boolean {
        if (payload.isEmpty()) return false
        val message = try {
            buildVideoMessage(nextMessageId(), selfPeerId, chatId, payload, durationMs.toULong())
        } catch (_: Exception) {
            return false
        }
        // Маршрутизация по доступным транспортам (spec §4.3). Wi-Fi Direct
        // используется для bulk-видео; если нет Wi-Fi Direct и gateway —
        // видео блокируется и предлагается отмена.
        val availability = availabilityForCurrentMode()
        val route = route(message, availability)
        if (route is Route.VideoBlocked) {
            videoBlocked = true
            return false
        }
        return enqueue(message)
    }

    /** Читает записанное видео из [uri] и отправляет через [sendVideo].
     *  Длительность [durationMs] приходит из экрана записи (spec §4.3:
     *  ≤60 с, ≤50 МБ проверяет ядро в [buildVideoMessage]). */
    fun sendVideoFromUri(
        context: android.content.Context,
        uri: Uri,
        durationMs: Long,
    ): Boolean {
        val payload = readBytes(context, uri)
        return sendVideo(payload, durationMs)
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
     *  транспорт онлайн и очередь непуста (spec §5.1). Маршрутизация через
     *  [route] (spec §4.2, §4.3): high → BLE (фолбэк → Wi-Fi Direct),
     *  bulk → Wi-Fi Direct (фолбэк → BLE). Если ни один транспорт недоступен —
     *  сообщение остаётся в очереди (store-and-forward, не теряется). */
    fun drain() {
        // Явный TTL очереди (7 дней): просроченные записи удаляются только
        // вместе с событием для UI, не молча. Требования ACK очищаем вместе
        // с записью. Проверка идёт и без доступного транспорта.
        try {
            val expired = outbox.dropExpired()
            if (expired.isNotEmpty()) {
                for (event in expired) {
                    try {
                        deliveryRegistry?.clearRequiredPeers(event.messageId)
                    } catch (_: Exception) {
                        // Требование без записи безвредно и будет перезаписано.
                    }
                    markUndelivered(event.messageId)
                }
                dropNotice = expired.first()
            }
        } catch (_: Exception) {
            // Ошибка БД: повторим проверку при следующем drain.
        }
        if (!transportSendInFlight.compareAndSet(false, true)) return
        var callbackOwnsFlag = false
        try {
            val bleTransport = transport
            val wifiTransportRef = wifiTransport
            // Маршрутизация по доступным транспортам с учётом MESH/INTERNET.
            val availability = availabilityForCurrentMode()
            // Peek: запись остаётся в SQLite до onSuccess транспорта. В полёте
            // только один send, иначе параллельный drain отправил бы дубль.
            val message = try {
                outbox.nextToSendForAvailability(
                    (System.currentTimeMillis() / 1000).toULong(),
                    availability,
                )
            } catch (_: Exception) {
                return
            }
            if (message == null) {
                val now = System.currentTimeMillis() / 1000
                val next = try {
                    outbox.nextRetryAtForAvailability(now.toULong(), availability)
                } catch (_: Exception) {
                    null
                }
                if (next != null) {
                    scheduleTransportRetry(
                        (next - now.toULong()).toLong().coerceAtLeast(1L)
                    )
                }
                return
            }
            if (message.sender == selfPeerId &&
                requiresDeliveryAckType(message.messageType) &&
                !isAllowedToSend()
            ) {
                DiagLog.d("RoyChat", "moderation parked id=${message.id.take(8)}")
                return
            }
            val mailboxExpiresAt = try {
                outbox.mailboxExpiresAt(message.id)
            } catch (_: Exception) {
                0uL
            }
            if (mailboxExpiresAt > 0uL) {
                val now = System.currentTimeMillis() / 1000
                if (now.toULong() < mailboxExpiresAt) {
                    DiagLog.d("RoyChat", "mailbox wait id=${message.id.take(8)}")
                    scheduleTransportRetry(
                        (mailboxExpiresAt - now.toULong()).toLong().coerceAtLeast(1L)
                    )
                    return
                }
                try {
                    outbox.removeSent(message.id)
                } catch (_: Exception) {
                }
                markUndelivered(message.id)
                DiagLog.w("RoyChat", "mailbox expired undelivered id=${message.id.take(8)}")
                transportCallbackHandler.post { drain() }
                return
            }
            DiagLog.d(
                "RoyChat",
                "drain id=${message.id.take(8)} type=${message.messageType} " +
                    "ble=${availability.ble} wifi=${availability.wifiDirect}",
            )
            val route = route(message, availability)
            val target = when (route) {
                is Route.Ble -> {
                    if (bleTransport != null && bleTransport.isRunning()) {
                        bleTransport
                    } else if (wifiTransportRef != null && wifiTransportRef.isRunning()) {
                        wifiTransportRef
                    } else {
                        DiagLog.d("RoyChat", "parked id=${message.id.take(8)} no BLE/Wi-Fi route")
                        return
                    }
                }
                is Route.WifiDirect -> {
                    if (wifiTransportRef != null && wifiTransportRef.isRunning()) {
                        wifiTransportRef
                    } else if (bleTransport != null && bleTransport.isRunning()) {
                        bleTransport
                    } else {
                        DiagLog.d("RoyChat", "parked id=${message.id.take(8)} no Wi-Fi route")
                        return
                    }
                }
                is Route.Relay -> {
                    val wss = wssTransport
                    if (wss != null && wss.isRunning()) {
                        wss
                    } else {
                        DiagLog.d("RoyChat", "parked id=${message.id.take(8)} no live gateway/WSS")
                        return
                    }
                }
                is Route.Wss -> {
                    val wss = wssTransport
                    if (wss != null && wss.isRunning()) {
                        wss
                    } else {
                        DiagLog.d("RoyChat", "parked id=${message.id.take(8)} no live WSS session")
                        return
                    }
                }
                is Route.VideoBlocked -> {
                    DiagLog.w("RoyChat", "video blocked: no Wi-Fi Direct connection")
                    videoBlocked = true
                    return
                }
            }
            val encoded = try {
                encodeMessage(message)
            } catch (e: Exception) {
                DiagLog.e("RoyChat", "encode failed ${e.javaClass.simpleName}")
                return
            }
            val awaitingAck = try {
                deliveryRegistry?.hasRequiredPeers(message.id) ?: false
            } catch (_: Exception) {
                false
            }
            if (requiresDeliveryAckType(message.messageType)) {
                updateLocalDeliveryStatus(message.id, DeliveryStatus.SENDING)
            }
            callbackOwnsFlag = true
            DiagLog.i(
                "RoyChat",
                "send id=${message.id.take(8)} type=${message.messageType} " +
                    "transport=${target.id} ackRequired=$awaitingAck bytes=${encoded.size}",
            )
            awaitingWssMailboxId = if (
                target.id == "wss" && awaitingAck
            ) {
                message.id
            } else {
                null
            }
            try {
                target.send(
                    encoded,
                onSuccess = {
                    DiagLog.i(
                        "RoyChat",
                        "transport accepted id=${message.id.take(8)} ackRequired=$awaitingAck",
                    )
                    var retryDelaySeconds = 0uL
                    try {
                        if (target.id == "wss") {
                            // WSS-сессия приняла кадр: её отдельная история
                            // неудач больше не блокирует запись.
                            try {
                                outbox.clearRouteAttempts(message.id, "wss")
                            } catch (_: Exception) {
                            }
                        }
                        if (awaitingAck) {
                            // Транспорт принял кадр, но это ещё не доставка
                            // получателю. Оставляем сообщение до DeliveryAck;
                            // таймер повторит передачу, если ACK потерян.
                            val now = System.currentTimeMillis() / 1000
                            retryDelaySeconds = outbox.recordAckTimeout(
                                message.id,
                                now.toULong(),
                            )
                            if (retryDelaySeconds > 0uL) {
                                updateLocalDeliveryStatus(message.id, DeliveryStatus.SENT)
                            }
                        } else {
                            outbox.removeSent(message.id)
                            // Без ожидаемых ACK-пиров транспорт уже принял
                            // кадр: не оставлять локальный статус SENDING (↗).
                            if (requiresDeliveryAckType(message.messageType)) {
                                updateLocalDeliveryStatus(message.id, DeliveryStatus.SENT)
                            }
                        }
                    } catch (_: Exception) {
                        // Запись останется в очереди; дедуп получателя
                        // защищает от дубля после сбоя БД.
                    } finally {
                        transportCallbackHandler.removeCallbacksAndMessages(null)
                        transportRetryScheduled.set(false)
                        transportSendInFlight.set(false)
                        if (retryDelaySeconds > 0uL) {
                            scheduleTransportRetry(retryDelaySeconds.toLong())
                        } else {
                            // Callback BLE может быть синхронным: следующий send
                            // планируем на main loop, без рекурсии по очереди.
                            transportCallbackHandler.post { drain() }
                        }
                    }
                },
                    onError = { error ->
                        if (error is com.hive.messenger.transport.PermanentSendException) {
                            // Ошибка не исчезнет от повтора (например, payload
                            // больше лимита relay). Убираем из очереди и
                            // явно показываем FAILED вместо вечного SENT.
                            try {
                                outbox.removeSent(message.id)
                            } catch (_: Exception) {
                            }
                            markUndelivered(message.id)
                            transportCallbackHandler.removeCallbacksAndMessages(null)
                            transportRetryScheduled.set(false)
                            transportSendInFlight.set(false)
                            DiagLog.w(
                                "RoyChat",
                                "transport permanently failed id=${message.id.take(8)}: " +
                                    (error.message ?: error.javaClass.simpleName),
                            )
                            transportCallbackHandler.post { drain() }
                        } else {
                            // Не удаляем: сообщение остаётся в персистентной очереди
                            // с сохранённой экспоненциальной задержкой следующей попытки.
                            val now = System.currentTimeMillis() / 1000
                            val delaySeconds = try {
                                if (target.id == "wss") {
                                    outbox.recordWssFailure(message.id, now.toULong())
                                } else {
                                    outbox.recordSendFailure(message.id, now.toULong())
                                }
                            } catch (_: Exception) {
                                0uL
                            }
                            transportCallbackHandler.removeCallbacksAndMessages(null)
                            transportRetryScheduled.set(false)
                            transportSendInFlight.set(false)
                            DiagLog.w(
                                "RoyChat",
                                "transport failed id=${message.id.take(8)} " +
                                    "delay=${delaySeconds}s: ${error.message ?: error.javaClass.simpleName}",
                            )
                            if (delaySeconds > 0uL) {
                                updateLocalDeliveryStatus(message.id, DeliveryStatus.QUEUED)
                                scheduleTransportRetry(delaySeconds.toLong())
                            }
                        }
                    },
                )
            } catch (e: Exception) {
                DiagLog.e("RoyChat", "send call failed ${e.javaClass.simpleName}")
                callbackOwnsFlag = false
            }
        } finally {
            if (!callbackOwnsFlag) transportSendInFlight.set(false)
        }
    }

    /**
     * Обрабатывает входящий байт-массив из транспорта: декодирует,
     * дешифрует ключом группы (spec §7), дедуплицирует ([Dedup]), сохраняет
     * в хранилище и добавляет в ленту.
     *
     * Служебные [MessageType.DELIVERY_ACK] (spec §5.5) не показываются в ленте:
     * они переводят исходное исходящее сообщение из SENT в DELIVERED (✓ → ✓✓).
     * Обычные входящие сообщения, наоборот, порождают ответный ACK отправителю.
     */
    private fun alreadySeen(id: String): Boolean = try {
        dedup.contains(id)
    } catch (_: Exception) {
        false
    }

    private fun rememberSeen(id: String): Boolean = try {
        dedup.insert(id)
    } catch (_: Exception) {
        // Ошибка реестра — не теряем сообщение (fail-open только для БД).
        true
    }

    fun onIncoming(data: ByteArray) {
        val raw = try {
            decodeMessage(data)
        } catch (e: Exception) {
            DiagLog.w(
                "RoyChat",
                "incoming decode failed bytes=${data.size} ${e.javaClass.simpleName}",
            )
            return
        }
        // Личное сообщение (spec §7): маршрутизируется в [DirectMessageStore]
        // по recipient == selfPeerId, а не в групповую ленту. Дешифруется
        // ключом пары (не ключом группы) — поэтому проверка DM идёт ДО
        // group-key расшифровки.
        if (raw.messageType == MessageType.PLUGIN_PEER) {
            if (selfDmAddress.isEmpty() || raw.recipient != selfDmAddress) return
            if (alreadySeen(raw.id)) return
            if (isDmPeerBlocked?.invoke(raw.sender) == true) return
            val dm = tryDecryptDm(raw) ?: return
            val envelope = com.hive.messenger.plugin.PluginInviteDm.parse(dm.payload) ?: return
            if (envelope.kind != com.hive.messenger.core.PluginPeerKind.INVITE) {
                if (envelope.kind == com.hive.messenger.core.PluginPeerKind.DATA) {
                    val payload = try {
                        java.util.Base64.getDecoder().decode(envelope.payloadBase64)
                    } catch (_: Exception) {
                        return
                    }
                    val handled = pluginDataHandler?.invoke(
                        dm.id,
                        raw.sender,
                        envelope.sessionId,
                        envelope.targetPluginId,
                        envelope.applicationType,
                        payload,
                    ) == true
                    if (!handled) return
                    rememberSeen(raw.id)
                    sendDeliveryAck(dm.id, dm.sender)
                    recordDeliveryAck(dm.id, dm.sender)
                    return
                }
                val accept = when (envelope.kind) {
                    com.hive.messenger.core.PluginPeerKind.ACCEPT -> true
                    com.hive.messenger.core.PluginPeerKind.DECLINE -> false
                    else -> return
                }
                val handled = pluginInviteControlHandler?.invoke(
                    raw.sender,
                    envelope.sessionId,
                    envelope.targetPluginId,
                    accept,
                ) == true
                if (!handled) return
                rememberSeen(raw.id)
                sendDeliveryAck(dm.id, dm.sender)
                recordDeliveryAck(dm.id, dm.sender)
                return
            }
            val store = dmStore ?: return
            val deviceSecret = identityKeyPair?.secretKey ?: return
            val hasDmHistory = try {
                store.list(raw.sender, 1u, com.hive.messenger.directByteBuffer(deviceSecret))
                    .isNotEmpty()
            } catch (_: Exception) {
                false
            }
            // DM-приглашение из общей группы допустимо и как первое сообщение
            // нового DM-треда; вне групп нужна уже существующая переписка.
            val sharedGroupMember = members.value.any {
                it != selfPeerId && dmAddressForMember(it) == raw.sender
            }
            if (!hasDmHistory && !sharedGroupMember) {
                DiagLog.w("RoyChat", "plugin invite rejected: no eligible relationship")
                return
            }
            try {
                store.insert(
                    dm.id,
                    dm.sender,
                    dm.recipient,
                    dm.payload,
                    (System.currentTimeMillis() / 1000).toULong(),
                    DeliveryStatus.DELIVERED,
                    com.hive.messenger.directByteBuffer(deviceSecret),
                )
            } catch (_: Exception) {
                return
            }
            rememberSeen(raw.id)
            dmListener?.invoke(dm.id, dm.sender)
            sendDeliveryAck(dm.id, dm.sender)
            recordDeliveryAck(dm.id, dm.sender)
            return
        }
        if (raw.messageType == MessageType.DIRECT) {
            if (selfDmAddress.isEmpty() || raw.recipient != selfDmAddress) return
            if (alreadySeen(raw.id)) {
                // Повтор DM после потери ACK: подтверждаем только если этот
                // входящий DM действительно сохранён локально.
                val known = try {
                    dmStore?.hasMessage(raw.id, raw.sender, raw.recipient) == true
                } catch (_: Exception) {
                    false
                }
                if (known && raw.sender != selfDmAddress) {
                    sendDeliveryAck(raw.id, raw.sender)
                }
                return
            }
            if (handleIncomingDm(raw)) {
                rememberSeen(raw.id)
            }
            return
        }
        // EPOCH_SECRET — исторический group-key welcome, после полного
        // перехода на Sender Keys не обрабатывается и состояние не меняет.
        if (raw.messageType == MessageType.EPOCH_SECRET) {
            return
        }
        // Синхронизация DAG (этап 16, spec §23.7): манифест владения или
        // досылка событий (анти-entropy). Payload НЕ шифруется ключом группы
        // (содержимое — подписанные события + хеши манифеста), поэтому
        // обрабатывается ДО group-key расшифровки.
        if (raw.messageType == MessageType.DAG_SYNC) {
            if (alreadySeen(raw.id)) return
            if (raw.sender == selfPeerId) {
                rememberSeen(raw.id)
                return
            }
            if (!handleDagSync(raw)) {
                DiagLog.w("RoyChat", "DAG_SYNC rejected/unverified id=${raw.id.take(8)}")
                return
            }
            rememberSeen(raw.id)
            DiagLog.i("RoyChat", "DAG_SYNC accepted id=${raw.id.take(8)}")
            relayOpaque(raw)
            return
        }
        // Обмен публичными ключами — self-signed public keys; не шифруется
        // group key, иначе новый участник не смог бы получить ключи.
        if (raw.messageType == MessageType.PUBLIC_KEY_EXCHANGE) {
            if (alreadySeen(raw.id)) return
            DiagLog.i("RoyChat", "public key exchange received")
            val accepted = handlePublicKeyExchange(raw)
            rememberSeen(raw.id)
            if (accepted) relayOpaque(raw)
            return
        }
        // SenderKeyDistribution защищён ML-KEM и подписью; обработка до
        // дедупликации: при неудаче повторная доставка должна быть возможна.
        if (raw.messageType == MessageType.SENDER_KEY_DISTRIBUTION) {
            if (alreadySeen(raw.id)) return
            if (handleSenderKeyDistribution(raw)) {
                DiagLog.i("RoyChat", "sender key distribution accepted id=${raw.id.take(8)}")
                rememberSeen(raw.id)
            } else if (raw.recipient != selfPeerId &&
                verifySenderKeyDistributionForRelay(raw)
            ) {
                DiagLog.i("RoyChat", "sender key distribution relay id=${raw.id.take(8)}")
                rememberSeen(raw.id)
                relayOpaque(raw)
            }
            return
        }
        // Повтор уже обработанного группового сообщения. Если старый sender
        // key удалён после ротации, повтор нельзя расшифровать заново; но
        // сохранённый входящий факт доказывает доставку — отвечаем ACK снова.
        if (alreadySeen(raw.id) && requiresDeliveryAck(raw) && raw.sender != selfPeerId) {
            val known = try {
                storage.hasIncoming(raw.id, chatId)
            } catch (_: Exception) {
                false
            }
            if (known) sendDeliveryAck(raw.id, raw.sender)
            return
        }
        // Дешифрование ключом группы (spec §7): payload восстанавливается.
        // При ошибке (нет ключа, повреждён пакет) сообщение отбрасывается —
        // зашифрованный payload без ключа нечитаем.
        val message = tryDecrypt(raw) ?: run {
            DiagLog.w(
                "RoyChat",
                "decrypt/verify failed type=${raw.messageType} id=${raw.id.take(8)}",
            )
            return
        }
        // Дедупликация только после успешной аутентификации/расшифровки:
        // недоставленное из-за отсутствия ключа сообщение не должно
        // блокировать повторную доставку.
        if (!rememberSeen(raw.id)) {
            // Повтор уже доставленного сообщения: исходный ACK мог потеряться.
            // После успешной аутентификации отправляем ACK ещё раз.
            if (requiresDeliveryAck(message) && message.sender != selfPeerId) {
                sendDeliveryAck(message.id, message.sender)
            }
            return
        }
        // Собственное сообщение вернулось эхом через соседа — не сохраняем
        // вторую входящую копию и не пересылаем снова. Реакции на себя уже
        // применены отправителем локально.
        if (message.sender == selfPeerId) {
            DiagLog.d("RoyChat", "own echo ignored id=${message.id.take(8)}")
            return
        }
        // Многопрыжковый relay: уже проверенный шифртекст передаём соседям.
        relayAuthenticated(message)
        // Служебное подтверждение доставки/прочтения (spec §5.5): переводим
        // исходное сообщение в DELIVERED/READ. Не сохраняем в ленту, не шлём
        // ответный ACK.
        if (message.messageType == MessageType.DELIVERY_ACK) {
            val ackedId = try {
                deliveryAckAckedId(message)
            } catch (_: Exception) {
                null
            } ?: return
            val isRead = try {
                deliveryAckIsRead(message)
            } catch (_: Exception) {
                false
            } ?: false
            // Записываем ACK в локальный реестр (spec §5.5): отправитель
            // получает подтверждение от получателя и записывает его.
            val kind = if (isRead) AckKind.READ else AckKind.DELIVERED
            recordDeliveryAck(ackedId, message.sender, kind)
            markDelivered(ackedId)
            // Удаляем из outbox только когда подтвердили ВСЕ получатели,
            // зафиксированные при отправке. Read-ACK считается и доставкой.
            val allConfirmed = try {
                deliveryRegistry?.allRequiredDelivered(ackedId) ?: false
            } catch (_: Exception) {
                false
            }
            if (allConfirmed) {
                try {
                    if (outbox.removeSent(ackedId)) {
                        deliveryRegistry?.clearRequiredPeers(ackedId)
                    }
                } catch (_: Exception) {
                    // Ошибка БД: останется до следующего ACK/перезапуска.
                }
            }
            DiagLog.i(
                "RoyChat",
                "ACK received kind=$kind id=${ackedId.take(8)} allConfirmed=$allConfirmed",
            )
            return
        }
        // Реакция на сообщение (spec §15.9): служебное сообщение-событие.
        // Обновляем состояние реакций в ленте. Не сохраняем в Storage,
        // не шлём ответный ACK.
        if (message.messageType == MessageType.REACTION) {
            val parsed = try {
                parseReaction(message)
            } catch (_: Exception) {
                null
            } ?: return
            applyReaction(parsed.messageId, message.sender, parsed.emoji)
            return
        }
        // Ротация ключа группы (spec §3, §7): служебное сообщение с новой
        // эпохой. Синхронизация состояния группы между устройствами (этап 2,
        // раздел 7): применяем эпоху к [GroupVault] и сбрасываем кэш ключа —
        // новый ключ выводится лениво при следующем обращении. Не сохраняем
        // в ленту, не шлём ответный ACK.
        if (message.messageType == MessageType.GROUP_KEY_ROTATE) {
            // Переходный сетевой тип вытеснен подписанным DAG-событием
            // Rotate; старые сообщения не меняют эпоху.
            return
        }
        // Обмен публичными ключами X25519 (этап 17, MLS): сохраняем public_key
        // отправителя в [IdentityStore] для ECDH-шифрования DM. Не сохраняем
        // в ленту, не шлём ответный ACK.
        if (message.messageType == MessageType.PUBLIC_KEY_EXCHANGE) {
            handlePublicKeyExchange(message)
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
        // Ответное подтверждение delivery_to отправителю (spec §5.5):
        // получатель сообщает «доставлено», отправитель показывает ✓✓.
        DiagLog.i(
            "RoyChat",
            "incoming stored type=${message.messageType} id=${message.id.take(8)}",
        )
        sendDeliveryAck(message.id, message.sender)
    }

    /** Переводит исходное сообщение в статус DELIVERED (✓ → ✓✓): обновляет
     *  хранилище и ленту для групповых сообщений; для DM — статус в
     *  [DirectMessageStore]. Если сообщение не найдено (например, пришло из
     *  другого чата) — тихий пропуск; ошибка не критична для UX. */
    private fun markDelivered(messageId: String) {
        // Статус производный от реестра ACK: read-ACK даёт READ, delivered —
        // DELIVERED. Сохраняем именно производный статус и в Storage.
        val newStatus = getDeliveryStatus(messageId)
        try {
            storage.setDeliveryStatus(messageId, newStatus)
        } catch (_: Exception) {
            // Группового сообщения нет — возможно, это DM. Обновим DM-хранилище.
        }
        messages.value = messages.value.map { stored ->
            if (stored.id == messageId && stored.deliveryStatus != newStatus) {
                stored.copy(deliveryStatus = newStatus)
            } else {
                stored
            }
        }
        // DM: обновляем статус в DirectMessageStore (отправителю DM нужен ✓✓).
        try {
            dmStore?.setDeliveryStatus(messageId, newStatus)
        } catch (_: Exception) {
            // DM не найден в хранилище — тихий пропуск.
        }
    }

    /** Локальная стадия отправки (Queued/Sending/Sent), не подтверждение
     *  доставки. Не понижает уже полученные Delivered/Read. */
    private fun updateLocalDeliveryStatus(messageId: String, status: DeliveryStatus) {
        val registryStatus = getDeliveryStatus(messageId)
        if (registryStatus == DeliveryStatus.DELIVERED || registryStatus == DeliveryStatus.READ) {
            return
        }
        try {
            storage.setDeliveryStatus(messageId, status)
        } catch (_: Exception) {
            // Возможно, это DM — обновим его хранилище ниже.
        }
        messages.value = messages.value.map { stored ->
            if (stored.id == messageId && stored.direction == Direction.OUT) {
                stored.copy(deliveryStatus = status)
            } else {
                stored
            }
        }
        try {
            dmStore?.setDeliveryStatus(messageId, status)
        } catch (_: Exception) {
            // DM не найден — тихий пропуск.
        }
    }

    /** Терминальная локальная ошибка (TTL/очередь): сообщение больше не
     *  будет отправляться; UI показывает явный статус вместо ✓. */
    private fun markUndelivered(messageId: String) {
        try {
            storage.setDeliveryStatus(messageId, DeliveryStatus.FAILED)
        } catch (_: Exception) {
            // Возможно, это DM.
        }
        messages.value = messages.value.map { stored ->
            if (stored.id == messageId) {
                stored.copy(deliveryStatus = DeliveryStatus.FAILED)
            } else {
                stored
            }
        }
        try {
            dmStore?.setDeliveryStatus(messageId, DeliveryStatus.FAILED)
        } catch (_: Exception) {
            // DM не найден — тихий пропуск.
        }
    }

    /** Обрабатывает self-signed обмен публичными ключами X25519/ML-KEM/
     *  Ed25519/ML-DSA: проверяет привязку к group-scoped peer_id, сохраняет
     *  group и DM ключи, затем отдаёт свой sender key действующим участникам. */
    private fun handlePublicKeyExchange(message: Message): Boolean {
        val store = identityStore ?: return false
        val parsed = try {
            parsePublicKeyExchange(com.hive.messenger.directByteBuffer(message.payload))
        } catch (_: Exception) {
            null
        } ?: return false
        val keys = parsed.publicKeys
        if (keys.x25519Public.size != 32) return false
        // Привязка ключа к group-scoped peer_id: нельзя сохранить ключи
        // одного устройства под чужим автором сообщения.
        val expectedPeerId = try {
            deriveGroupPeerId(chatId, com.hive.messenger.directByteBuffer(keys.x25519Public))
        } catch (_: Exception) {
            return false
        }
        if (expectedPeerId != message.sender) return false
        val dmAddr = dmAddress(keys.x25519Public)
        val fullKeys = PeerPublicKeys(
            peerId = message.sender,
            x25519Public = keys.x25519Public,
            mlkemPublic = keys.mlkemPublic,
            ed25519Public = keys.ed25519Public,
            mldsaPublic = keys.mldsaPublic,
        )
        val dmKeys = PeerPublicKeys(
            peerId = dmAddr,
            x25519Public = keys.x25519Public,
            mlkemPublic = keys.mlkemPublic,
            ed25519Public = keys.ed25519Public,
            mldsaPublic = keys.mldsaPublic,
        )
        return try {
            store.saveGroupPeerPublicKeys(chatId, message.sender, fullKeys)
            store.saveDmPeerPublicKeys(dmKeys)
            profileStore?.groupPeerName(chatId, message.sender)?.let { name ->
                profileStore?.savePeerName(chatId, message.sender, dmAddr, name)
            }
            if (message.sender in members.value) {
                currentEpoch()?.let { ensureOwnSenderKey(it) }
            }
            true
        } catch (_: Exception) {
            // Ошибка сохранения: ключ не сохранён; DM с этим участником
            // не будет зашифрован (ECDH невозможен без ключа партнёра).
            false
        }
    }

    /** Принимает SenderKeyDistribution: проверяет подпись/принадлежность
     *  отправителю, ML-KEM-декапсулирует общий секрет и распаковывает sender
     *  key. Ключ сохраняется только после всех проверок (fail-closed). */
    private fun handleSenderKeyDistribution(message: Message): Boolean {
        if (message.recipient != selfPeerId || selfPeerId.isEmpty()) return false
        if (selfPeerId !in members.value) return false
        if (message.sender !in members.value) return false
        val epoch = currentEpoch() ?: return false
        val senderKeys = try {
            identityStore?.getGroupPeerPublicKeys(chatId, message.sender)
        } catch (_: Exception) {
            null
        } ?: return false
        val parsed = try {
            parseSenderKeyDistribution(
                message,
                com.hive.messenger.directByteBuffer(senderKeys.ed25519Public),
                com.hive.messenger.directByteBuffer(senderKeys.mldsaPublic),
            )
        } catch (_: Exception) {
            null
        } ?: return false
        if (parsed.groupId != chatId || parsed.senderPeerId != message.sender) return false
        if (parsed.epoch != epoch) return false
        val seed = identityKeyPair?.secretKemSeed ?: return false
        return try {
            val shared = mlKemDecapsulate(
                com.hive.messenger.directByteBuffer(seed),
                com.hive.messenger.directByteBuffer(parsed.kemCiphertext),
            )
            val senderKey = unwrapSenderKeyForMember(
                com.hive.messenger.directByteBuffer(parsed.wrappedSenderKey),
                com.hive.messenger.directByteBuffer(shared),
                chatId,
                parsed.epoch,
                parsed.senderPeerId,
            )
            senderKey.size == 32 && writeSenderKey(message.sender, parsed.epoch, senderKey)
        } catch (_: Exception) {
            false
        }
    }

    /** Промежуточный узел не может распаковать sender key (он зашит под
     *  ML-KEM получателя), но может проверить подпись отправителя, группу,
     *  epoch и активность участников перед multi-hop relay. */
    private fun verifySenderKeyDistributionForRelay(message: Message): Boolean {
        if (message.sender == selfPeerId || message.sender !in members.value) return false
        if (message.recipient !in members.value) return false
        val epoch = currentEpoch() ?: return false
        val senderKeys = try {
            identityStore?.getGroupPeerPublicKeys(chatId, message.sender)
        } catch (_: Exception) {
            null
        } ?: return false
        val parsed = try {
            parseSenderKeyDistribution(
                message,
                com.hive.messenger.directByteBuffer(senderKeys.ed25519Public),
                com.hive.messenger.directByteBuffer(senderKeys.mldsaPublic),
            )
        } catch (_: Exception) {
            null
        } ?: return false
        return parsed.groupId == chatId &&
            parsed.senderPeerId == message.sender &&
            parsed.epoch == epoch
    }

    /** Отправляет полный публичный набор ключей всем участникам группы
     *  ([MessageType.PUBLIC_KEY_EXCHANGE], этап B). Вызывается при первом
     *  открытии чата (когда transport доступен). Payload формата v2 —
     *  [buildPublicKeyExchangePayloadV2]: [x25519_pk || mlkem_ek || ed25519_pk
     *  || mldsa_vk || sig_ed25519 || sig_mldsa]; обе подписи (Ed25519 и
     *  ML-DSA) защищают от подмены ключей в mesh. Шифруется ключом группы
     *  (как обычные сообщения). */
    fun sendPublicKeyExchange() {
        val keyPair = identityKeyPair ?: return
        // Формат v2 (этап B): полный набор ключей (X25519 + ML-KEM + Ed25519
        // + ML-DSA) с двойной подписью — аутентификация обмена на уровне
        // обоих наборов алгоритмов.
        val payload = try {
            buildPublicKeyExchangePayloadV2(keyPair)
        } catch (_: Exception) {
            return
        }
        val message = Message(
            id = nextMessageId(),
            sender = selfPeerId,
            recipient = chatId,
            messageType = MessageType.PUBLIC_KEY_EXCHANGE,
            priority = Priority.HIGH,
            payload = payload,
            sizeBytes = payload.size.toULong(),
            forwardedFrom = null,
        )
        try {
            // Public key exchange содержит только публичные ключи и
            // self-подписи; не шифруется sender/group key, иначе новый
            // участник не смог бы начать bootstrap до получения ключей.
            outbox.push(message)
        } catch (_: Exception) {
            return
        }
        drain()
    }

    /** Человекочитаемая метка участника; ключ остаётся идентификатором. */
    fun memberLabel(peerId: String): String {
        val name = profileStore?.groupPeerName(chatId, peerId)
        if (!name.isNullOrBlank()) return name
        return if (peerId == selfPeerId) "Вы" else peerId.take(10)
    }

    /** DM-адрес участника, если его публичный ключ уже получен в группе. */
    fun dmAddressForMember(peerId: String): String? {
        val keys = try {
            identityStore?.getGroupPeerPublicKeys(chatId, peerId)
        } catch (_: Exception) {
            null
        } ?: return null
        return dmAddress(keys.x25519Public)
    }

    /** Обрабатывает синхронизацию DAG ([MessageType.DAG_SYNC], этап 16,
     *  spec §23.7): извлекает события из payload, проверяет подписи по
     *  ключам автора из [IdentityStore] и вставляет их в [DagStore].
     *  Протокол анти-entropy: манифест → запрос отсутствующих id → досылка
     *  событий. Ответы не порождают новых манифестов, поэтому обмен
     *  завершается. Невалидный payload или ошибка — тихий пропуск. */
    private fun handleDagSync(message: Message): Boolean {
        val store = dagStore ?: return false
        val parsed = try {
            parseDagSync(message)
        } catch (_: Exception) {
            null
        } ?: return false
        if (parsed.groupId != chatId) return false
        // Манифест и запросы должны быть аутентифицированы автором: без этого
        // multi-hop relay позволял бы усиливать произвольный спам-поток.
        val signerKeys = try {
            identityStore?.getGroupPeerPublicKeys(chatId, message.sender)
        } catch (_: Exception) {
            null
        } ?: return false
        val validSignature = try {
            verifyDagSyncSignature(
                message,
                com.hive.messenger.directByteBuffer(signerKeys.ed25519Public),
                com.hive.messenger.directByteBuffer(signerKeys.mldsaPublic),
            )
        } catch (_: Exception) {
            false
        }
        if (!validSignature) return false
        // Досылка событий: проверяем подписи по ключам автора из
        // IdentityStore и вставляем в DagStore.
        val validatedEvents = mutableListOf<DagEvent>()
        for (event in parsed.events) {
            if (event.groupId != parsed.groupId) continue
            val authorKeys = try {
                identityStore?.getGroupPeerPublicKeys(chatId, event.author)
            } catch (_: Exception) {
                null
            } ?: continue
            val valid = try {
                verifyDagEvent(
                    event,
                    com.hive.messenger.directByteBuffer(authorKeys.ed25519Public),
                    com.hive.messenger.directByteBuffer(authorKeys.mldsaPublic),
                )
            } catch (_: Exception) {
                false
            }
            if (!valid) continue
            validatedEvents.add(event)
        }
        val nowMs = System.currentTimeMillis().toULong()
        // §26: сначала применяем модерационные события пакета, чтобы ban/mute
        // действовал и на JOIN, пришедший в том же DAG sync.
        for (event in validatedEvents) {
            try {
                moderationLedger?.applyEvent(event, members.value, nowMs)
            } catch (_: Exception) {
                // Повторим после обновления состава для запроса нового участника.
            }
        }
        val acceptedEvents = mutableListOf<DagEvent>()
        for (event in validatedEvents) {
            if (event.kind == DagEventKind.JOIN) {
                if (moderationLedger == null) {
                    DiagLog.w("RoyChat", "JOIN rejected: moderation ledger unavailable")
                    continue
                }
                val restricted = try {
                    moderationLedger.bannedUntil(chatId, event.author, nowMs) != null ||
                        moderationLedger.mutedUntil(chatId, event.author, nowMs) != null
                } catch (_: Exception) {
                    true
                }
                if (restricted) {
                    DiagLog.w("RoyChat", "JOIN rejected: active moderation sanction")
                    continue
                }
            }
            if (moderationLedger != null &&
                (event.kind == DagEventKind.VOTE ||
                    event.kind == DagEventKind.MODERATION_REQUEST ||
                    event.kind == DagEventKind.MODERATION_VOTE)
            ) {
                val restrictedAuthor = try {
                    moderationLedger.bannedUntil(chatId, event.author, nowMs) != null ||
                        moderationLedger.mutedUntil(chatId, event.author, nowMs) != null
                } catch (_: Exception) {
                    true
                }
                if (restrictedAuthor) {
                    DiagLog.w("RoyChat", "Vote/request rejected: author is moderated")
                    continue
                }
            }
            try {
                store.insert(event)
            } catch (_: Exception) {
                // Ошибка вставки (дубликат, БД) — пропускаем.
            }
            acceptedEvents.add(event)
        }
        // Применяем membership-события с кворумом и обновляем состав (этап 17).
        applyPendingMembers()
        // Модерационные события применяем только после member update и
        // проверки подписи; ledger идемпотентно игнорирует повторы event_id.
        for (event in acceptedEvents) {
            try {
                moderationLedger?.applyEvent(
                    event,
                    members.value,
                    nowMs,
                )
            } catch (_: Exception) {
                // Недопустимое/устаревшее событие не влияет на права.
            }
        }
        refreshModerationStatus()
        // В ответ на запрос досылаем только известные нам события этой
        // группы; неизвестные id молча игнорируются.
        if (parsed.requestedEventIds.isNotEmpty()) {
            sendDagSync(message.sender, parsed.requestedEventIds)
        }
        // Получили манифест: запрашиваем недостающие нам события.
        if (parsed.eventIds.isNotEmpty()) {
            try {
                val local = store.manifest(chatId)
                val remote = DagManifest(parsed.groupId, parsed.eventIds)
                val missing = missingEvents(local, remote)
                if (missing.isNotEmpty()) {
                    sendDagRequest(message.sender, missing)
                }
            } catch (_: Exception) {
                // Повторим при следующем контакте.
            }
        }
        return true
    }

    /** Применяет membership-события с кворумом majority и обновляет состав
     *  группы (этап 17, spec §23.10). Вызывается после приёма DAG-событий
     *  и при открытии чата. Состав доступен через [members]. */
    fun applyPendingMembers() {
        val log = membershipLog ?: return
        val store = dagStore ?: return
        val nowMs = System.currentTimeMillis().toULong()
        try {
            log.clearExpiredExclusions(nowMs)
            moderationLedger?.let { ledger ->
                for (peer in log.state(chatId).members) {
                    val until = ledger.bannedUntil(chatId, peer, nowMs)
                    if (until != null) log.excludeBanned(chatId, peer, until)
                }
            }
        } catch (_: Exception) {
            // Ошибка БД: ниже повторно читаем/применяем state.
        }
        try {
            val before = try {
                log.state(chatId)
            } catch (_: Exception) {
                null
            }
            val creds = try {
                groupVault?.get(chatId)
            } catch (_: Exception) {
                null
            } ?: return
            // Join/leave — сразу при валидном proof приглашения; remove —
            // по явным голосам. Пароль нужен только для проверки HMAC proof.
            val state = log.applyPendingWithPassword(
                chatId,
                creds.password,
                (System.currentTimeMillis() / 1000).toULong(),
            )
            members.value = state.members
            val active = state.members.toSet()
            val applied = state.appliedEvents.toSet()
            // Для отображения берём тот же топологический порядок, что и ядро.
            val events = store.topologicalOrder(chatId) ?: emptyList()
            val votes = mutableMapOf<Pair<String, String>, Boolean>()
            for (event in events) {
                if (event.kind != DagEventKind.VOTE) continue
                val vote = try {
                    decodeMembershipVotePayload(com.hive.messenger.directByteBuffer(event.payload))
                } catch (_: Exception) {
                    null
                } ?: continue
                // Первый голос участника по предложению окончателен.
                if ((event.author to vote.proposalEventId) !in votes) {
                    votes[event.author to vote.proposalEventId] = vote.approve
                }
            }
            val proposals = mutableListOf<MembershipProposalView>()
            for (event in events) {
                if (event.eventId in applied) continue
                // Только удаление требует голосования; join/leave применяются
                // автоматически по proof/авторству и не показываются заявками.
                if (event.kind != DagEventKind.REMOVE) continue
                val payload = try {
                    decodeMembershipPayload(com.hive.messenger.directByteBuffer(event.payload))
                } catch (_: Exception) {
                    null
                } ?: continue
                val eligible = state.members.filter { it != payload.peerId }
                var approve = 0
                var reject = 0
                for (member in eligible) {
                    when (votes[member to event.eventId]) {
                        true -> approve += 1
                        false -> reject += 1
                        null -> Unit
                    }
                }
                val selfVote = votes[selfPeerId to event.eventId]
                proposals += MembershipProposalView(
                    eventId = event.eventId,
                    kind = event.kind,
                    targetPeerId = payload.peerId,
                    author = event.author,
                    approvals = approve,
                    rejections = reject,
                    required = eligible.size / 2 + 1,
                    selfVote = selfVote,
                    canVote = selfPeerId in active &&
                        selfPeerId != payload.peerId &&
                        selfVote == null,
                )
            }
            membershipProposals.value = proposals
            // Сначала применяем уже существующие DAG Rotate-события.
            applyDagRotations()
            // Join/rekey: новый действующий участник получает собственный
            // sender key автоматически; остальные досылают ему свой ключ.
            if (selfPeerId in active) {
                val wasMember = selfPeerId in (before?.members ?: emptyList())
                val beforeApplied = before?.appliedEvents?.toSet() ?: emptySet()
                val newApplied = applied - beforeApplied
                if (newApplied.isNotEmpty()) {
                    pruneDeliveryRequirements(active)
                }
                val alreadyRotated = events.any { event ->
                    event.kind == DagEventKind.ROTATE &&
                        event.parents.any { parent -> parent in newApplied }
                }
                if (wasMember && newApplied.isNotEmpty() && !alreadyRotated) {
                    // Подтверждённые auto-join/leave или кворум remove: все
                    // действующие участники переводят свои sender keys на
                    // новую эпоху. Rotate подписан и привязан к событию.
                    rotateEpoch(newApplied.toList())
                } else if (!wasMember) {
                    currentEpoch()?.let { ensureOwnSenderKey(it) }
                }
            }
        } catch (_: Exception) {
            // Ошибка применения (БД) — состав не обновлён (повтор при
            // следующем контакте).
        }
    }

    /** Подписывает и сохраняет DAG-событие от имени устройства. */
    private fun appendDagEvent(
        kind: DagEventKind,
        payload: ByteArray,
        parents: List<String>,
    ): DagEvent? {
        val keyPair = identityKeyPair ?: return null
        val store = dagStore ?: return null
        return try {
            val events = store.eventsForGroup(chatId)
            val lamport = (events.maxOfOrNull { it.lamport } ?: 0uL) + 1uL
            val event = buildDagEvent(
                DagEventInput(
                    groupId = chatId,
                    kind = kind,
                    author = selfPeerId,
                    lamport = lamport,
                    parents = parents,
                    payload = payload,
                    signingKey = keyPair.secretSigningKey,
                    signingKeyPq = keyPair.secretSigningKeyPq,
                )
            )
            if (store.insert(event)) {
                event
            } else {
                null
            }
        } catch (_: Exception) {
            null
        }
    }

    /** Создаёт signed membership-предложение и рассылает его через DAG_SYNC.
     *  Голосование всегда явное: само событие не считается голосом. */
    fun proposeMembership(kind: DagEventKind, targetPeerId: String): Boolean {
        val store = dagStore ?: return false
        if (kind != DagEventKind.LEAVE &&
            kind != DagEventKind.REMOVE
        ) return false
        val active = members.value.toSet()
        val selfIsMember = selfPeerId in active
        val allowed = when (kind) {
            DagEventKind.LEAVE -> targetPeerId == selfPeerId && selfIsMember
            DagEventKind.REMOVE -> selfIsMember && targetPeerId != selfPeerId
            else -> false
        }
        if (!allowed) return false
        val events = try {
            store.eventsForGroup(chatId)
        } catch (_: Exception) {
            emptyList()
        }
        val applied = try {
            membershipLog?.state(chatId)?.appliedEvents?.toSet() ?: emptySet()
        } catch (_: Exception) {
            emptySet()
        }
        // Не плодим одинаковые ожидающие предложения от этого устройства.
        val duplicate = events.any { event ->
            if (event.eventId in applied) return@any false
            if (event.author != selfPeerId) return@any false
            if (event.kind != kind) return@any false
            val decoded = try {
                decodeMembershipPayload(com.hive.messenger.directByteBuffer(event.payload))
            } catch (_: Exception) {
                null
            }
            decoded?.peerId == targetPeerId
        }
        if (duplicate) return false
        val payload = try {
            membershipPayloadFor(targetPeerId)
        } catch (_: Exception) {
            return false
        }
        val event = appendDagEvent(kind, payload, emptyList()) ?: return false
        // Событие ещё не применено, но его можно досылать как обычный push.
        sendDagSync(chatId, listOf(event.eventId))
        applyPendingMembers()
        return true
    }

    /** Создаёт подписанный запрос модерации §25 и рассылает его в DAG. */
    fun proposeModeration(action: ModerationAction, targetPeerId: String): Boolean {
        val ledger = moderationLedger ?: return false
        if (!isAllowedToSend()) return false
        if (selfPeerId !in members.value || targetPeerId == selfPeerId) return false
        val caseId = "mod-${nextMessageId()}"
        val salt = ByteArray(16)
        java.security.SecureRandom().nextBytes(salt)
        val payload = try {
            encodeModerationRequestPayload(
                ModerationRequestPayload(
                    caseId = caseId,
                    target = targetPeerId,
                    action = action,
                    reason = "user report",
                    salt = salt,
                )
            )
        } catch (_: Exception) {
            return false
        }
        val event = appendDagEvent(
            DagEventKind.MODERATION_REQUEST,
            payload,
            emptyList(),
        ) ?: return false
        return try {
            ledger.applyEvent(
                event,
                members.value,
                System.currentTimeMillis().toULong(),
            )
            refreshModerationStatus()
            sendDagSync(chatId, listOf(event.eventId))
            true
        } catch (_: Exception) {
            false
        }
    }

    fun castModerationVote(caseId: String, approve: Boolean): Boolean {
        val ledger = moderationLedger ?: return false
        if (!isAllowedToSend()) return false
        val payload = try {
            encodeModerationVotePayload(
                ModerationVotePayload(caseId = caseId, approve = approve)
            )
        } catch (_: Exception) {
            return false
        }
        val event = appendDagEvent(
            DagEventKind.MODERATION_VOTE,
            payload,
            emptyList(),
        ) ?: return false
        return try {
            ledger.applyEvent(event, members.value, System.currentTimeMillis().toULong())
            refreshModerationStatus()
            sendDagSync(chatId, listOf(event.eventId))
            true
        } catch (_: Exception) {
            false
        }
    }

    private fun emitPendingModerationDecisions() {
        val ledger = moderationLedger ?: return
        val now = System.currentTimeMillis().toULong()
        val pending = try {
            ledger.pendingPassedDecisions(chatId, now)
        } catch (_: Exception) {
            return
        }
        for (decision in pending) {
            val kind: DagEventKind
            val payload: ByteArray = try {
                if (decision.action == ModerationAction.MUTE) {
                    kind = DagEventKind.MUTE
                    encodeModerationMutePayload(
                        ModerationMutePayload(
                            caseId = decision.caseId,
                            target = decision.target,
                            untilMs = decision.untilMs,
                            decidedBy = decision.mechanism,
                            reason = decision.reason,
                        )
                    )
                } else {
                    kind = DagEventKind.BAN
                    encodeModerationBanPayload(
                        ModerationBanPayload(
                            caseId = decision.caseId,
                            target = decision.target,
                            untilMs = decision.untilMs,
                            decidedBy = decision.mechanism,
                            reason = decision.reason,
                        )
                    )
                }
            } catch (_: Exception) {
                continue
            }
            val event = appendDagEvent(kind, payload, emptyList()) ?: continue
            try {
                ledger.applyEvent(event, members.value, now)
                ledger.markDecisionEmitted(decision.caseId, now)
                sendDagSync(chatId, listOf(event.eventId))
                if (decision.action == ModerationAction.REMOVE) {
                    applyPendingMembers()
                }
            } catch (_: Exception) {
                continue
            }
        }
    }

    /** Явный подписанный голос действующего участника по предложению.
     *  Повторный голос отклоняется до создания события. */
    fun voteMembership(proposalId: String, approve: Boolean): Boolean {
        val log = membershipLog ?: return false
        val store = dagStore ?: return false
        if (identityKeyPair == null) return false
        if (!isAllowedToSend()) return false
        val events = try {
            store.eventsForGroup(chatId)
        } catch (_: Exception) {
            return false
        }
        val proposal = events.firstOrNull { it.eventId == proposalId } ?: return false
        if (proposal.kind != DagEventKind.REMOVE) return false
        val target = try {
            decodeMembershipPayload(com.hive.messenger.directByteBuffer(proposal.payload)).peerId
        } catch (_: Exception) {
            return false
        }
        val state = try {
            log.state(chatId)
        } catch (_: Exception) {
            return false
        }
        if (selfPeerId !in state.members || selfPeerId == target) return false
        val alreadyVoted = events.any { event ->
            if (event.kind != DagEventKind.VOTE || event.author != selfPeerId) return@any false
            val vote = try {
                decodeMembershipVotePayload(com.hive.messenger.directByteBuffer(event.payload))
            } catch (_: Exception) {
                null
            }
            vote?.proposalEventId == proposalId
        }
        if (alreadyVoted) return false
        val payload = try {
            membershipVotePayloadFor(proposalId, approve)
        } catch (_: Exception) {
            return false
        }
        val event = appendDagEvent(DagEventKind.VOTE, payload, listOf(proposalId))
            ?: return false
        sendDagSync(chatId, listOf(event.eventId))
        applyPendingMembers()
        return true
    }

    /** Покидающий/новый участник создаёт своё предложение один раз.
     *  Join-клиент не может сам себя принять: нужны голоса действующих. */
    fun proposeOwnJoinIfNeeded() {
        if (members.value.contains(selfPeerId)) return
        val store = dagStore ?: return
        val events = try {
            store.eventsForGroup(chatId)
        } catch (_: Exception) {
            return
        }
        val applied = try {
            membershipLog?.state(chatId)?.appliedEvents?.toSet() ?: emptySet()
        } catch (_: Exception) {
            return
        }
        var pendingOwnId: String? = null
        val pendingOwn = events.any { event ->
            if (event.eventId in applied) return@any false
            if (event.kind != DagEventKind.JOIN || event.author != selfPeerId) return@any false
            val payload = try {
                decodeMembershipPayload(com.hive.messenger.directByteBuffer(event.payload))
            } catch (_: Exception) {
                null
            }
            if (payload?.peerId == selfPeerId) pendingOwnId = event.eventId
            payload?.peerId == selfPeerId
        }
        if (pendingOwn) {
            // Повторно транслируем уже созданное proof-Join событие: после
            // перехода в чат транспорт мог ещё не знать о новой заявке.
            pendingOwnId?.let { sendDagSync(chatId, listOf(it)) }
        }
    }

    /** Отправляет манифест владения группы (список event_id, которыми
     *  владеет это устройство) всем участникам ([MessageType.DAG_SYNC],
     *  этап 16). Вызывается при открытии чата (анти-entropy: обмен
     *  манифестами при контакте). */
    fun sendDagManifest() {
        val store = dagStore ?: return
        val keyPair = identityKeyPair ?: return
        val manifest = try {
            store.manifest(chatId)
        } catch (_: Exception) {
            null
        } ?: return
        val message = try {
            buildSignedDagSyncMessage(
                nextMessageId(),
                selfPeerId,
                chatId,
                chatId,
                manifest.eventIds,
                emptyList(),
                emptyList(),
                keyPair,
            )
        } catch (e: Exception) {
            DiagLog.w(
                "RoyChat",
                "dag manifest build failed: ${e.javaClass.simpleName}: ${e.message}",
            )
            return
        }
        try {
            val dropped = outbox.push(message)
            DiagLog.d(
                "RoyChat",
                "dag manifest queued id=${message.id.take(8)} events=${manifest.eventIds.size} dropped=${dropped.size}",
            )
        } catch (e: Exception) {
            // Ошибка очереди — манифест не отправлен (повтор при следующем
            // контакте).
            DiagLog.w(
                "RoyChat",
                "dag manifest queue failed: ${e.javaClass.simpleName}: ${e.message}",
            )
        }
        drain()
    }

    /** Отправляет недостающие DAG-события ([MessageType.DAG_SYNC]) по запросу
     *  участника [peer]: выбирает из [DagStore] события с указанными
     *  event_id и досылает. */
    fun sendDagSync(peer: String, eventIds: List<String>) {
        val store = dagStore ?: return
        val keyPair = identityKeyPair ?: return
        val events = try {
            store.eventsByIds(eventIds).filter { it.groupId == chatId }
        } catch (_: Exception) {
            emptyList()
        }
        if (events.isEmpty()) return
        val message = try {
            buildSignedDagSyncMessage(
                nextMessageId(),
                selfPeerId,
                peer,
                chatId,
                emptyList(),
                events,
                emptyList(),
                keyPair,
            )
        } catch (_: Exception) {
            return
        }
        try {
            outbox.push(message)
        } catch (_: Exception) {
            // Ошибка очереди — досылка не отправлена.
        }
        drain()
    }

    /** Запрашивает у [peer] отсутствующие локально DAG-события
     *  ([MessageType.DAG_SYNC] с непустым `requested_event_ids`). */
    private fun sendDagRequest(peer: String, eventIds: List<String>) {
        val keyPair = identityKeyPair ?: return
        val message = try {
            buildSignedDagSyncMessage(
                nextMessageId(),
                selfPeerId,
                peer,
                chatId,
                emptyList(),
                emptyList(),
                eventIds,
                keyPair,
            )
        } catch (_: Exception) {
            return
        }
        try {
            outbox.push(message)
        } catch (_: Exception) {
            return
        }
        drain()
    }

    /** Формирует и отправляет [MessageType.DELIVERY_ACK] подтверждение
     *  доставки/прочтения исходного сообщения (spec §5.5). ACK адресзуется
     *  исходному отправителю; payload = [kind:u8][acked_id:UTF-8].
     *
     *  ACK — служебное: НЕ показывается в ленте и НЕ сохраняется в Storage,
     *  поэтому не идёт через [enqueue]; кладётся прямо в очередь
     *  store-and-forward (шифрование применяется как к обычным сообщениям —
     *  получатель дешифрует ключом группы) и запускает [drain]. */
    private fun sendDeliveryAck(ackedId: String, peer: String, isRead: Boolean = false) {
        val ack = try {
            buildDeliveryAckMessage(
                nextMessageId(),
                selfPeerId,
                peer,
                ackedId,
                isRead,
            )
        } catch (_: Exception) {
            return
        }
        val encrypted = encryptForSend(ack) ?: return
        try {
            outbox.push(encrypted)
        } catch (_: Exception) {
            // Ошибка очереди: подтверждение не отправлено; исходное сообщение
            // останется с ✓ у отправителя (допустимая деградация).
            return
        }
        drain()
    }

    /** Записывает подтверждение доставки/прочтения в локальный реестр
     *  (spec §5.5). Вызывается при получении сообщения (delivered) и при
     *  открытии сообщения (read). Используется для меню «Посмотрели». */
    private fun recordDeliveryAck(messageId: String, peer: String, kind: AckKind = AckKind.DELIVERED) {
        val registry = deliveryRegistry ?: return
        try {
            registry.recordAck(messageId, peer, kind)
        } catch (_: Exception) {
            // Ошибка записи в реестр — не критично для UX.
        }
    }

    /** Отмечает сообщение как прочитанное (spec §5.5): отправляет read-ACK
     *  исходному отправителю. Вызывается при открытии входящего сообщения
     *  (долгое нажатие → меню «Посмотрели» для исходящих; для входящих —
     *  при просмотре). Read-ACK адресзуется исходному отправителю. */
    fun markRead(messageId: String, peer: String) {
        // Отправляем read-ACK исходному отправителю (spec §5.5).
        sendDeliveryAck(messageId, peer, isRead = true)
    }

    /** Возвращает список участников, прочитавших сообщение (spec §5.5).
     *  Используется для меню «Посмотрели» (долгое нажатие на исходящее
     *  сообщение). Пустой список, если реестр недоступен или сообщений нет. */
    fun getReadPeers(messageId: String): List<String> {
        val registry = deliveryRegistry ?: return emptyList()
        return try {
            registry.ackedPeers(messageId, AckKind.READ)
        } catch (_: Exception) {
            emptyList()
        }
    }

    /** Возвращает производный статус сообщения из реестра подтверждений
     *  (spec §5.5). Используется для индикаторов ✓/✓✓. */
    private fun getDeliveryStatus(messageId: String): DeliveryStatus {
        val registry = deliveryRegistry ?: return DeliveryStatus.SENT
        return try {
            when (registry.status(messageId)) {
                com.hive.messenger.core.RegistryStatus.SENT -> DeliveryStatus.SENT
                com.hive.messenger.core.RegistryStatus.DELIVERED -> DeliveryStatus.DELIVERED
                com.hive.messenger.core.RegistryStatus.READ -> DeliveryStatus.READ
            }
        } catch (_: Exception) {
            DeliveryStatus.SENT
        }
    }

    // --- Реакции (spec §15.9) ---

    /** Применяет входящую реакцию к состоянию ленты: peer реагирует на
     *  сообщение (emoji) или снимает реакцию (emoji пустой/отсутствует —
     *  удаление). Вызывается из onIncoming при приёме [MessageType.REACTION]. */
    private fun applyReaction(messageId: String, peer: String, emoji: String) {
        reactions.value = reactions.value.toMutableMap().apply {
            val peerMap = this[messageId]?.toMutableMap() ?: mutableMapOf()
            if (emoji.isEmpty()) {
                peerMap.remove(peer)
            } else {
                peerMap[peer] = emoji
            }
            if (peerMap.isEmpty()) {
                remove(messageId)
            } else {
                this[messageId] = peerMap
            }
        }
    }

    /** Отправляет реакцию [MessageType.REACTION] (spec §15.9): сообщение
     *  с payload {message_id, emoji}. Реакция адресует всем участникам
     *  чата (recipient = chatId). Приоритет высокий (служебное). */
    fun sendReaction(messageId: String, emoji: String) {
        if (!isAllowedToSend()) return
        val reaction = try {
            buildReactionMessage(
                nextMessageId(),
                selfPeerId,
                chatId,
                messageId,
                emoji,
            )
        } catch (_: Exception) {
            return
        }
        val encrypted = encryptForSend(reaction) ?: return
        try {
            outbox.push(encrypted)
        } catch (_: Exception) {
            // Ошибка очереди: реакция не отправлена; допустимая деградация.
            return
        }
        // Применяем локально (своё состояние обновляется сразу).
        applyReaction(messageId, selfPeerId, emoji)
        drain()
    }

    /** Снимает свою реакцию с сообщения (spec §15.9): отправляет пустую
     *  реакцию (emoji = ""), получатели удаляют её из состояния. */
    fun removeReaction(messageId: String) {
        sendReaction(messageId, "")
    }

    /** Применяет все DAG-события Rotate с максимальной эпохой: эпоха
     *  монотонна, событие подписано автором и синхронизируется протоколом
     *  anti-entropy. Для новой эпохи каждый участник генерирует собственный
     *  sender key. Возвращает true, если эпоха изменилась. */
    private fun applyDagRotations(): Boolean {
        val creds = try {
            groupVault?.get(chatId)
        } catch (_: Exception) {
            null
        } ?: return false
        val events = try {
            dagStore?.eventsForGroup(chatId)
        } catch (_: Exception) {
            null
        } ?: return false
        // Автоматическая ротация причинно зависит от membership-событий,
        // которые она подтверждает. Не применяем её, пока эти события не
        // применены локально: иначе можно раздать новый ключ уже удалённому.
        val appliedMembership = try {
            membershipLog?.state(chatId)?.appliedEvents?.toSet() ?: emptySet()
        } catch (_: Exception) {
            emptySet()
        }
        var target = creds.epoch
        for (event in events) {
            if (event.kind != DagEventKind.ROTATE) continue
            if (event.parents.any { parent -> parent !in appliedMembership }) continue
            val epoch = try {
                parseGroupKeyRotatePayload(com.hive.messenger.directByteBuffer(event.payload))
            } catch (_: Exception) {
                null
            } ?: continue
            if (epoch > target) target = epoch
        }
        if (target <= creds.epoch) return false
        try {
            groupVault?.setEpoch(chatId, target)
        } catch (_: Exception) {
            return false
        }
        senderKeySharedWith = emptySet()
        senderKeySharedEpoch = null
        if (selfPeerId in members.value) {
            ensureOwnSenderKey(target)
            // После успешной ротации старые эпохи больше не нужны;
            // удаляем их, включая ключи ушедших участников.
            try {
                senderKeysStore?.pruneOldSenderKeys(chatId, target)
            } catch (_: Exception) {
                // Повторим очистку при следующей ротации/запуске.
            }
        }
        return true
    }

    /** Создаёт подписанное DAG-событие Rotate (epoch = current+1) и рассылает
     *  его всем через DAG_SYNC. parents связывают ротацию с причиной
     *  (membership-событием). Возвращает новую эпоху или null при отказе. */
    private fun rotateEpoch(parents: List<String>): UInt? {
        val epoch = currentEpoch() ?: return null
        val newEpoch = epoch + 1u
        val payload = try {
            buildGroupKeyRotatePayload(newEpoch)
        } catch (_: Exception) {
            null
        } ?: return null
        val event = appendDagEvent(DagEventKind.ROTATE, payload, parents) ?: return null
        sendDagSync(chatId, listOf(event.eventId))
        applyDagRotations()
        return newEpoch
    }

    /** Явная ротация пользователя: создаёт DAG-событие Rotate (не сетевой
     *  GROUP_KEY_ROTATE) и применяет его локально. Возвращает новую эпоху. */
    fun sendKeyRotate(): UInt? {
        if (selfPeerId.isEmpty() || selfPeerId !in members.value) return null
        return rotateEpoch(emptyList())
    }

    /** Активный участник выпускает новый QR на 10 минут; старые истекают по TTL. */
    fun createFreshInvite(): Boolean {
        val creds = try {
            groupVault?.get(chatId)
        } catch (_: Exception) {
            null
        } ?: return false
        if (selfPeerId.isEmpty() || selfPeerId !in members.value) return false
        return try {
            val invite = createInvite(
                chatId,
                creds.epoch.toUInt(),
                creds.password,
                (System.currentTimeMillis() / 1000).toULong(),
            )
            inviteQr = generateInviteQr(invite)
            true
        } catch (_: Exception) {
            false
        }
    }

    fun dismissInvite() {
        inviteQr = null
    }

    /** Обрабатывает входящее DM ([MessageType.DIRECT]): дешифрует ключом
     *  пары (spec §7), сохраняет в [DirectMessageStore] и уведомляет UI
     *  через [dmListener]. Ответный ACK отправляет [DmState] после
     *  приёма — DM-поток отделён от группового.
     *
     *  Маршрутизация по recipient == selfPeerId: peer_id выводится из
     *  device-ключей (spec §26.2, см. selfPeerId). */
    private fun handleIncomingDm(raw: Message): Boolean {
        if (selfDmAddress.isEmpty() || raw.recipient != selfDmAddress) return false
        val dm = try {
            tryDecryptDm(raw) ?: return false
        } catch (_: Exception) {
            return false
        }
        if (isDmPeerBlocked?.invoke(dm.sender) == true) return true
        // DM адресованы нам: recipient == selfPeerId. Сохраняем в хранилище
        // DM (шифрование at rest **устройство-специфичным** ключом —
        // DirectMessageStore.insert с device_secret из identityKeyPair).
        val store = dmStore ?: return false
        val deviceSecret = identityKeyPair?.secretKey ?: return false
        val nowSec = System.currentTimeMillis() / 1000
        try {
            store.insert(
                dm.id,
                dm.sender,
                dm.recipient,
                dm.payload,
                nowSec.toULong(),
                DeliveryStatus.DELIVERED,
                com.hive.messenger.directByteBuffer(deviceSecret),
            )
        } catch (_: Exception) {
            return false
        }
        dmListener?.invoke(dm.id, dm.sender)
        // Ответное подтверждение delivery_to отправителю DM (spec §5.5:
        // DM используют общий ACK-механизм). ACK адресзуется исходному
        // отправителю DM.
        sendDeliveryAck(dm.id, dm.sender)
        // Записываем ACK в локальный реестр (spec §5.5): для меню «Посмотрели».
        recordDeliveryAck(dm.id, dm.sender)
        return true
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
    wifiTransport: Transport?,
    outbox: PersistentOutbox,
    dedup: Dedup,
    micPermissionGranted: () -> Boolean = { true },
    groupVault: GroupVault? = null,
    dmStore: DirectMessageStore? = null,
    cameraPermissionGranted: () -> Boolean = { true },
    identityStore: IdentityStore? = null,
    identityKeyPair: IdentityKeyPair? = null,
    deliveryRegistry: DeliveryRegistry? = null,
    dagStore: DagStore? = null,
    membershipLog: MembershipLog? = null,
    moderationLedger: ModerationLedger? = null,
    profileStore: ProfileStore? = null,
    senderKeysStore: SenderKeysStore? = null,
    keystoreEncrypt: (ByteArray) -> ByteArray = { it },
    keystoreDecrypt: (ByteArray) -> ByteArray = { it },
    wssTransport: Transport? = null,
    transportModeProvider: () -> TransportMode = { TransportMode.AUTO },
): ChatState {
    return remember(storage, chatId, transport, wifiTransport, wssTransport, outbox, dedup, groupVault, dmStore, identityStore, identityKeyPair, deliveryRegistry, dagStore, membershipLog, senderKeysStore, profileStore, moderationLedger) {
        ChatState(
            storage = storage,
            chatId = chatId,
            transport = transport,
            wifiTransport = wifiTransport,
            wssTransport = wssTransport,
            transportModeProvider = transportModeProvider,
            outbox = outbox,
            dedup = dedup,
            micPermissionGranted = micPermissionGranted,
            groupVault = groupVault,
            dmStore = dmStore,
            cameraPermissionGranted = cameraPermissionGranted,
            identityStore = identityStore,
            identityKeyPair = identityKeyPair,
            deliveryRegistry = deliveryRegistry,
            dagStore = dagStore,
            membershipLog = membershipLog,
            moderationLedger = moderationLedger,
            profileStore = profileStore,
            senderKeysStore = senderKeysStore,
            keystoreEncrypt = keystoreEncrypt,
            keystoreDecrypt = keystoreDecrypt,
        )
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
fun ChatScreen(
    state: ChatState,
    onOpenDm: (String) -> Unit = {},
    selectedTransport: TransportMode = TransportMode.AUTO,
    transportStatus: TransportStatus = TransportStatus(false, false),
    onSelectTransportMode: (TransportMode) -> Unit = {},
) {
    val context = LocalContext.current
    LaunchedEffect(state.chatId) {
        state.sendPublicKeyExchange()
    }
    LaunchedEffect(state.chatId) {
        while (true) {
            state.refreshModerationStatus()
            kotlinx.coroutines.delay(1000)
        }
    }
    val listState = rememberLazyListState()
    val messages = state.messages.value
    val reactions = state.reactions.value

    // Состояние меню «Посмотрели» (spec §5.5): какое сообщение открыто в меню.
    var readPeersMessageId by remember { mutableStateOf<String?>(null) }
    // Состояние панели выбора реакции (spec §15.9): какое сообщение выбрано.
    var reactionTargetId by remember { mutableStateOf<String?>(null) }
    var photoViewerMessageId by remember { mutableStateOf<String?>(null) }

    // Инициализация состава группы при открытии чата (этап 17): применяем
    // membership-события с кворумом и обновляем [ChatState.members].
    LaunchedEffect(state.chatId) {
        state.applyPendingMembers()
        state.proposeOwnJoinIfNeeded()
        state.sendDagManifest()
    }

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
        TransportModeSelector(
            selected = selectedTransport,
            status = transportStatus,
            onSelect = onSelectTransportMode,
        )
        // Индикатор состава группы (этап 17, spec §23.10): количество
        // участников из membership-лога. Показывается только если состав
        // известен (не пуст) и есть больше одного участника.
        val memberCount = state.members.value.size
        if (memberCount > 1) {
            MembersIndicator(memberCount)
        }
            MembershipPanel(state, onOpenDm)
        Box(
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth(),
        ) {
            if (messages.isEmpty()) {
                EmptyChatHint()
            } else {
                LazyColumn(
                    state = listState,
                    modifier = Modifier
                        .fillMaxSize()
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
                        MessageBubble(
                            message = message,
                            isLastInSeries = isLastInSeries,
                            isFirstInSeries = isFirstInSeries,
                            reactions = reactions[message.id] ?: emptyMap(),
                            myReaction = reactions[message.id]?.get(state.selfPeerId),
                            onToggleReaction = { emoji ->
                                if (reactions[message.id]?.get(state.selfPeerId) == emoji) {
                                    state.removeReaction(message.id)
                                } else {
                                    state.sendReaction(message.id, emoji)
                                }
                            },
                            onPhotoClick = { photoViewerMessageId = message.id },
                            onLongClick = {
                                // Панель выбора реакции (spec §15.9) — для любого
                                // сообщения (входящего и исходящего).
                                reactionTargetId = message.id
                            },
                        )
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

        // Диалог отмены видео (spec §4.3): «Видео не может быть отправлено.
        // Отменить отправку?» — вместо постановки в бесконечную очередь.
        if (state.videoBlocked) {
            VideoBlockedDialog(onDismiss = state::dismissVideoBlocked)
        }

        // Диалог «Посмотрели» (spec §5.5): список участников, прочитавших
        // сообщение. Открывается по долгому нажатию на исходящее сообщение.
        readPeersMessageId?.let { messageId ->
            val readPeers = state.getReadPeers(messageId)
            ReadPeersDialog(
                readPeers = readPeers,
                onDismiss = { readPeersMessageId = null },
            )
        }

        // Панель выбора реакции (spec §15.9): открывается по долгому нажатию
        // на любое сообщение. Набор эмодзи + (для исходящих) кнопка
        // «Посмотрели».
        reactionTargetId?.let { messageId ->
            val selected = messages.firstOrNull { it.id == messageId }
            val isOutgoing = selected?.direction == Direction.OUT
            val canCopy = selected?.messageType == MessageType.TEXT
            val dmAddress = selected?.takeIf {
                it.direction == Direction.IN &&
                    it.messageType in setOf(
                        MessageType.TEXT,
                        MessageType.VOICE,
                        MessageType.PHOTO,
                        MessageType.FILE,
                        MessageType.SHORT_VIDEO,
                    )
            }?.let { state.dmAddressForMember(it.sender) }
            ReactionPickerDialog(
                isOutgoing = isOutgoing,
                canCopy = canCopy,
                onReaction = { emoji ->
                    state.sendReaction(messageId, emoji)
                    reactionTargetId = null
                },
                onCopy = {
                    if (selected != null) {
                        copyMessageText(context, selected.payload.toString(Charsets.UTF_8))
                        Toast.makeText(
                            context,
                            context.getString(R.string.message_copied),
                            Toast.LENGTH_SHORT,
                        ).show()
                    }
                    reactionTargetId = null
                },
                onViewed = if (isOutgoing) {
                    {
                        readPeersMessageId = messageId
                        reactionTargetId = null
                    }
                } else {
                    null
                },
                onMessageAuthor = dmAddress?.let { address ->
                    {
                        reactionTargetId = null
                        onOpenDm(address)
                    }
                },
                onDismiss = { reactionTargetId = null },
            )
        }
        photoViewerMessageId?.let { messageId ->
            val photo = messages.firstOrNull { it.id == messageId }
            if (photo != null) {
                PhotoViewerDialog(
                    payload = photo.payload,
                    onDismiss = { photoViewerMessageId = null },
                )
            }
        }

        // Экран записи видео (spec §4.3): поверх чата при capturingVideo.
        if (state.capturingVideo) {
            VideoCaptureScreen(
                onVideoCaptured = { uri, durationMs ->
                    state.stopVideoCapture()
                    state.sendVideoFromUri(context, uri, durationMs)
                },
                onError = {
                    state.stopVideoCapture()
                },
                onBack = {
                    state.stopVideoCapture()
                },
            )
        }

        state.inviteQr?.let { matrix ->
            AlertDialog(
                onDismissRequest = state::dismissInvite,
                title = { Text(stringResource(R.string.invite_qr_title)) },
                text = {
                    Column(horizontalAlignment = Alignment.CenterHorizontally) {
                        QrCodeView(matrix = matrix, size = 220.dp)
                        Spacer(modifier = Modifier.height(8.dp))
                        Text(stringResource(R.string.scan_to_join))
                        Text(
                            text = stringResource(R.string.scan_to_join_expires),
                            style = MaterialTheme.typography.bodySmall,
                        )
                    }
                },
                confirmButton = {
                    Button(onClick = state::dismissInvite) {
                        Text(stringResource(R.string.read_peers_close))
                    }
                },
            )
        }

        val moderationBlocked =
            state.selfBannedUntilSec != null || state.selfMutedUntilSec != null
        if (moderationBlocked) {
            val until = state.selfBannedUntilSec ?: state.selfMutedUntilSec
            val label = if (state.selfBannedUntilSec != null) {
                stringResource(
                    R.string.moderation_removed_until,
                    java.text.SimpleDateFormat("dd.MM HH:mm", java.util.Locale.getDefault())
                        .format(java.util.Date(until!! * 1000)),
                )
            } else {
                stringResource(
                    R.string.moderation_muted_until,
                    java.text.SimpleDateFormat("HH:mm", java.util.Locale.getDefault())
                        .format(java.util.Date(until!! * 1000)),
                )
            }
            Text(
                text = label,
                color = MaterialTheme.colorScheme.error,
                style = MaterialTheme.typography.bodyMedium,
                modifier = Modifier.padding(horizontal = 16.dp, vertical = 4.dp),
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
            onSendPhotos = state::sendPhotos,
            onSendFile = state::sendFile,
            canCaptureVideo = state.canCaptureVideo,
            onSendVideo = state::startVideoCapture,
            moderationBlocked = moderationBlocked,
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

/**
 * Диалог отмены видео (spec §4.3): «Видео не может быть отправлено.
 * Отменить отправку?» — показывается, когда нет ни Wi-Fi Direct, ни
 * gateway ([Route.VideoBlocked]). Вместо бесконечной очереди предлагаётся
 * отмена.
 */
@Composable
private fun VideoBlockedDialog(onDismiss: () -> Unit) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.video_blocked_title)) },
        text = { Text(stringResource(R.string.video_blocked_message)) },
        confirmButton = {
            Button(onClick = onDismiss) {
                Text(stringResource(R.string.video_cancel_button))
            }
        },
    )
}

/**
 * Диалог «Посмотрели» (spec §5.5): список участников, прочитавших сообщение.
 *
 * Открывается по долгому нажатию на исходящее сообщение. Показывает peer_id
 * участников, которые подтвердили прочтение (read-ACK). Если список пуст —
 * показываем «Никто не посмотрел».
 */
@Composable
private fun ReadPeersDialog(
    readPeers: List<String>,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.read_peers_title)) },
        text = {
            if (readPeers.isEmpty()) {
                Text(stringResource(R.string.read_peers_empty))
            } else {
                Column {
                    readPeers.forEach { peer ->
                        Text(
                            text = peer,
                            style = MaterialTheme.typography.bodyMedium,
                            modifier = Modifier.padding(vertical = 4.dp),
                        )
                    }
                }
            }
        },
        confirmButton = {
            Button(onClick = onDismiss) {
                Text(stringResource(R.string.read_peers_close))
            }
        },
    )
}

/** Набор быстрых реакций для панели выбора (spec §15.9). */
private val QUICK_REACTIONS = listOf(
    "👍", "❤️", "🔥", "😂", "😮", "😢",
    "😡", "🥰", "👏", "🙏", "💯", "🎉",
    "🤔", "😎", "🥳", "🤝", "💪", "👀",
    "✅", "❌", "😍", "😭", "🤯", "👎",
)

private val TEXT_EMOJIS = listOf(
    "😀", "😃", "😄", "😁", "😆", "😅",
    "😂", "🙂", "😉", "😊", "😍", "🥰",
    "😘", "😋", "😎", "🤩", "🥳", "🤔",
    "🤯", "😭", "😢", "😡", "👍", "👎",
    "👏", "🙏", "💪", "🤝", "👀", "❤️",
    "🔥", "🎉", "✅", "❌", "💯", "😴",
)

/**
 * Панель выбора реакции (spec §15.9): набор эмодзи + действия. Открывается
 * по долгому нажатию на сообщение. Для исходящих — кнопка «Посмотрели»
 * (открывает список прочитавших).
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ReactionPickerDialog(
    isOutgoing: Boolean,
    canCopy: Boolean,
    onReaction: (String) -> Unit,
    onCopy: () -> Unit,
    onViewed: (() -> Unit)?,
    onMessageAuthor: (() -> Unit)? = null,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.reaction_picker_title)) },
        text = {
            Column {
                // Сетка реакций: 24 эмодзи в 6 колонок, без выхода за экран.
                LazyVerticalGrid(
                    columns = GridCells.Fixed(6),
                    modifier = Modifier
                        .fillMaxWidth()
                        .height(184.dp),
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                    verticalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    gridItems(QUICK_REACTIONS) { emoji ->
                        Text(
                            text = emoji,
                            style = MaterialTheme.typography.headlineSmall,
                            textAlign = TextAlign.Center,
                            modifier = Modifier
                                .fillMaxWidth()
                                .combinedClickable(
                                    onClick = { onReaction(emoji) },
                                    onLongClick = {},
                                )
                                .padding(vertical = 6.dp),
                        )
                    }
                }
                Spacer(modifier = Modifier.height(12.dp))
                if (canCopy) {
                    Text(
                        text = stringResource(R.string.message_copy),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier
                            .combinedClickable(
                                onClick = onCopy,
                                onLongClick = {},
                            )
                            .padding(vertical = 4.dp),
                    )
                }
                // Посмотрели (только для исходящих).
                if (onViewed != null) {
                    Text(
                        text = stringResource(R.string.reaction_viewed),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier
                            .combinedClickable(
                                onClick = onViewed,
                                onLongClick = {},
                            )
                            .padding(vertical = 4.dp),
                    )
                }
                if (onMessageAuthor != null) {
                    Text(
                        text = stringResource(R.string.message_write_dm_author),
                        style = MaterialTheme.typography.bodyMedium,
                        color = MaterialTheme.colorScheme.primary,
                        modifier = Modifier
                            .combinedClickable(
                                onClick = onMessageAuthor,
                                onLongClick = {},
                            )
                            .padding(vertical = 4.dp),
                    )
                }
            }
        },
        confirmButton = {
            Button(onClick = onDismiss) {
                Text(stringResource(R.string.reaction_close))
            }
        },
    )
}

/**
 * Чипы реакций под пузырём сообщения (spec §15.9): эмодзи + счётчик
 * участников. Одна реакция на сообщение от участника; несколько участников
 * могут реагировать одной реакцией — счётчик показывает число участников.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ReactionChips(
    reactions: Map<String, String>,
    myReaction: String?,
    onToggleReaction: (String) -> Unit,
) {
    // Группируем: emoji → количество участников.
    val counts = reactions.values.groupingBy { it }.eachCount()
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        counts.forEach { (emoji, count) ->
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(10.dp))
                    .background(
                        if (myReaction == emoji) {
                            MaterialTheme.colorScheme.tertiaryContainer
                        } else {
                            MaterialTheme.colorScheme.surfaceVariant
                        }
                    )
                    .combinedClickable(
                        onClick = { onToggleReaction(emoji) },
                        onLongClick = {},
                    )
                    .padding(horizontal = 6.dp, vertical = 2.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(text = emoji, style = MaterialTheme.typography.bodyMedium)
                if (count > 1) {
                    Spacer(modifier = Modifier.width(2.dp))
                    Text(
                        text = count.toString(),
                        style = MaterialTheme.typography.labelSmall,
                        color = MaterialTheme.colorScheme.onSurfaceVariant,
                    )
                }
            }
        }
    }
}

@Composable
private fun PhotoViewerDialog(payload: ByteArray, onDismiss: () -> Unit) {
    val bitmap = remember(payload) {
        decodePhotoForViewer(unpackPhotoPayload(payload).image)
    }
    Dialog(
        onDismissRequest = onDismiss,
        properties = DialogProperties(
            usePlatformDefaultWidth = false,
            decorFitsSystemWindows = false,
        ),
    ) {
        Box(
            modifier = Modifier
                .fillMaxSize()
                .background(Color.Black)
                .clickable { onDismiss() },
            contentAlignment = Alignment.Center,
        ) {
            if (bitmap != null) {
                Image(
                    bitmap = bitmap.asImageBitmap(),
                    contentDescription = stringResource(R.string.photo_open_fullscreen),
                    contentScale = ContentScale.Fit,
                    modifier = Modifier.fillMaxSize(),
                )
            } else {
                Text(
                    text = stringResource(R.string.photo_viewer_error),
                    color = Color.White,
                )
            }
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
 * Индикатор состава группы (этап 17, spec §23.10): «Участников: N».
 *
 * Компактная строка над лентой сообщений; показывается, когда в группе
 * больше одного участника (состав выведен из membership-лога с кворумом).
 */
@Composable
private fun MembersIndicator(count: Int) {
    Text(
        text = stringResource(R.string.members_count, count),
        style = MaterialTheme.typography.labelSmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 4.dp),
        textAlign = TextAlign.Center,
    )
}

/** Панель управления membership: ожидающие заявки с явными голосами,
 *  добровольный выход и предложения об удалении участника. */
@Composable
private fun MembershipPanel(state: ChatState, onOpenDm: (String) -> Unit) {
    val members = state.members.value
    val proposals = state.membershipProposals.value
    val self = state.selfPeerId
    if (members.isEmpty() && proposals.isEmpty()) return
    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 2.dp),
    ) {
        if (proposals.isNotEmpty()) {
            Text(
                text = stringResource(R.string.membership_pending_title),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        for (proposal in proposals) {
            val requestLabel = when (proposal.kind) {
                DagEventKind.JOIN -> R.string.membership_request_join
                DagEventKind.LEAVE -> R.string.membership_request_leave
                else -> R.string.membership_request_remove
            }
            Text(
                text = stringResource(requestLabel, proposal.targetPeerId),
                style = MaterialTheme.typography.bodySmall,
            )
            Text(
                text = stringResource(
                    R.string.membership_votes_count,
                    proposal.approvals,
                    proposal.rejections,
                    proposal.required,
                ),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            when {
                proposal.selfVote == true -> Text(
                    text = stringResource(R.string.membership_voted_approve),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                proposal.selfVote == false -> Text(
                    text = stringResource(R.string.membership_voted_reject),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                proposal.canVote -> Row(verticalAlignment = Alignment.CenterVertically) {
                    TextButton(onClick = { state.voteMembership(proposal.eventId, true) }) {
                        Text(stringResource(R.string.membership_approve_button))
                    }
                    TextButton(onClick = { state.voteMembership(proposal.eventId, false) }) {
                        Text(stringResource(R.string.membership_reject_button))
                    }
                }
                proposal.kind == DagEventKind.JOIN && proposal.targetPeerId == self -> Text(
                    text = stringResource(R.string.membership_waiting_approval),
                    style = MaterialTheme.typography.labelSmall,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
        }
        if (self in members) {
            val leavePending = proposals.any {
                it.kind == DagEventKind.LEAVE && it.targetPeerId == self
            }
            LazyRow(verticalAlignment = Alignment.CenterVertically) {
                items(members.filter { it != self }) { member ->
                    val dmAddress = state.dmAddressForMember(member)
                    TextButton(
                        enabled = dmAddress != null,
                        onClick = { dmAddress?.let(onOpenDm) },
                    ) {
                        Text(
                            stringResource(
                                R.string.membership_message_member,
                                state.memberLabel(member),
                            )
                        )
                    }
                    if (members.size >= 5) {
                        TextButton(
                            onClick = {
                                state.proposeModeration(ModerationAction.MUTE, member)
                            },
                        ) {
                            Text(
                                stringResource(
                                    R.string.moderation_mute_member,
                                    state.memberLabel(member),
                                )
                            )
                        }
                        TextButton(
                            onClick = {
                                state.proposeModeration(ModerationAction.REMOVE, member)
                            },
                        ) {
                            Text(
                                stringResource(
                                    R.string.moderation_remove_member_action,
                                    state.memberLabel(member),
                                )
                            )
                        }
                    }
                }
                item {
                    TextButton(onClick = { state.createFreshInvite() }) {
                        Text(stringResource(R.string.membership_invite_button))
                    }
                }
                item {
                    TextButton(
                        enabled = !leavePending,
                        onClick = {
                            state.proposeMembership(DagEventKind.LEAVE, self)
                        },
                    ) {
                        Text(
                            stringResource(
                                if (leavePending) {
                                    R.string.membership_leave_pending
                                } else {
                                    R.string.membership_leave_button
                                }
                            )
                        )
                    }
                }
                items(members.filter { it != self }) { member ->
                    TextButton(
                        onClick = {
                            state.proposeMembership(DagEventKind.REMOVE, member)
                        },
                    ) {
                        Text(
                            stringResource(
                                R.string.membership_remove_member,
                                state.memberLabel(member),
                            )
                        )
                    }
                }
            }
        }
        if (state.moderationCaseIds.isNotEmpty()) {
            Text(
                text = stringResource(R.string.moderation_open_cases),
                style = MaterialTheme.typography.labelMedium,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            for (caseId in state.moderationCaseIds) {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text(
                        text = caseId.takeLast(8),
                        style = MaterialTheme.typography.bodySmall,
                        modifier = Modifier.weight(1f),
                    )
                    TextButton(onClick = {
                        state.castModerationVote(caseId, true)
                    }) {
                        Text(stringResource(R.string.moderation_vote_approve))
                    }
                    TextButton(onClick = {
                        state.castModerationVote(caseId, false)
                    }) {
                        Text(stringResource(R.string.moderation_vote_reject))
                    }
                }
            }
        }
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
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun MessageBubble(
    message: StoredMessage,
    isLastInSeries: Boolean,
    isFirstInSeries: Boolean,
    reactions: Map<String, String> = emptyMap(),
    myReaction: String? = null,
    onToggleReaction: (String) -> Unit = {},
    onPhotoClick: () -> Unit = {},
    onLongClick: () -> Unit = {},
) {
    val isOutgoing = message.direction == Direction.OUT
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
        Column(modifier = Modifier.widthIn(max = 300.dp)) {
            Column(
                modifier = Modifier
                    .widthIn(max = 300.dp)
                    .clip(bubbleShape)
                    .background(containerColor)
                    .combinedClickable(
                        onClick = {},
                        onLongClick = onLongClick,
                    )
                    .padding(horizontal = 12.dp, vertical = 8.dp),
            ) {
                when (message.messageType) {
                    MessageType.VOICE -> VoiceNoteBubble(message, contentColor)
                    MessageType.PHOTO -> MediaBubble(
                        message,
                        isPhoto = true,
                        contentColor = contentColor,
                        onPhotoClick = onPhotoClick,
                    )
                    MessageType.FILE -> MediaBubble(
                        message,
                        isPhoto = false,
                        contentColor = contentColor,
                        onPhotoClick = {},
                    )
                    MessageType.SHORT_VIDEO -> ShortVideoBubble(message, contentColor)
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
                        DeliveryStatusIcon(status = message.deliveryStatus, contentColor = contentColor)
                    }
                }
            }
            // Реакции под пузырём (spec §15.9): эмодзи + счётчик участников.
            if (reactions.isNotEmpty()) {
                Spacer(modifier = Modifier.height(4.dp))
                ReactionChips(
                    reactions = reactions,
                    myReaction = myReaction,
                    onToggleReaction = onToggleReaction,
                )
            }
        }
    }
}

/**
 * Короткое видео: заголовок ROYVID1 уже расшифрован, файл читается
 * MediaPlayer напрямую из памяти. Открытый видеофайл на диск не пишется.
 */
@Composable
private fun ShortVideoBubble(message: StoredMessage, contentColor: Color) {
    val parsed = remember(message.id, message.payload) {
        try {
            parseVideoPayload(com.hive.messenger.directByteBuffer(message.payload))
        } catch (_: Exception) {
            null
        }
    }
    if (parsed == null) {
        Text(
            text = stringResource(R.string.video_unavailable),
            style = MaterialTheme.typography.bodyMedium,
            color = contentColor,
        )
        return
    }
    val player = remember(message.id) { MediaPlayer() }
    val source = remember(message.id, parsed) { MemoryMediaDataSource(parsed.video) }
    var playing by remember(message.id) { mutableStateOf(false) }
    var prepared by remember(message.id) { mutableStateOf(false) }
    DisposableEffect(player) {
        onDispose {
            try {
                if (player.isPlaying) player.stop()
                player.reset()
            } catch (_: Exception) {
            }
            try {
                player.release()
            } catch (_: Exception) {
            }
            source.close()
        }
    }
    Column(modifier = Modifier.widthIn(max = 320.dp)) {
        AndroidView(
            modifier = Modifier
                .fillMaxWidth()
                .height(190.dp)
                .clip(RoundedCornerShape(12.dp))
                .background(Color.Black),
            factory = { context ->
                SurfaceView(context).also { view ->
                    view.holder.addCallback(object : SurfaceHolder.Callback {
                        override fun surfaceCreated(holder: SurfaceHolder) {
                            try {
                                player.setSurface(holder.surface)
                                if (!prepared) {
                                    player.setDataSource(source)
                                    player.setOnPreparedListener { prepared = true }
                                    player.setOnCompletionListener {
                                        playing = false
                                        try {
                                            player.seekTo(0)
                                        } catch (_: Exception) {
                                        }
                                    }
                                    player.prepareAsync()
                                }
                            } catch (_: Exception) {
                                prepared = false
                            }
                        }

                        override fun surfaceChanged(
                            holder: SurfaceHolder,
                            format: Int,
                            width: Int,
                            height: Int,
                        ) = Unit

                        override fun surfaceDestroyed(holder: SurfaceHolder) {
                            try {
                                player.setSurface(null)
                            } catch (_: Exception) {
                            }
                        }
                    })
                }
            },
        )
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(
                enabled = prepared,
                onClick = {
                    try {
                        if (player.isPlaying) {
                            player.pause()
                            playing = false
                        } else {
                            if (player.currentPosition >= player.duration - 100) player.seekTo(0)
                            player.start()
                            playing = true
                        }
                    } catch (_: Exception) {
                        playing = false
                    }
                },
            ) {
                Text(
                    stringResource(if (playing) R.string.video_pause else R.string.video_play)
                )
            }
            val seconds = parsed.durationMs.toLong() / 1000
            Text(
                text = "${seconds / 60}:${(seconds % 60).toString().padStart(2, '0')}",
                style = MaterialTheme.typography.labelMedium,
                color = contentColor,
            )
        }
    }
}

/**
 * Пузырь голосовой заметки (spec §4.2): кнопка воспроизведения (Play/Stop)
 * и длительность. При нажатии Opus-пакет декодируется ядром
 * ([decodeVoiceNote] в PCM) и проигрывается через [AudioTrack]; повторное
 * нажатие останавливает воспроизведение.
 */
@Composable
private fun VoiceNoteBubble(message: StoredMessage, contentColor: androidx.compose.ui.graphics.Color) {
    val durationSec = voiceDurationSeconds(message.payload)
    // Состояние воспроизведения для этого пузыря.
    var playing by remember(message.id) { mutableStateOf(false) }
    var track by remember(message.id) { mutableStateOf<AudioTrack?>(null) }

    fun stopPlayback() {
        track?.let { t ->
            try {
                t.stop()
            } catch (_: Exception) {
            }
            t.release()
        }
        track = null
        playing = false
    }

    // Останавливаем воспроизведение при уходе пузыря из Composition.
    DisposableEffect(message.id) {
        onDispose {
            track?.let { t ->
                try {
                    t.stop()
                } catch (_: Exception) {
                }
                t.release()
            }
        }
    }

    fun togglePlay() {
        if (playing) {
            stopPlayback()
            return
        }
        // Декодируем Opus → PCM и проигрываем через AudioTrack.
        val audio = try {
            decodeVoiceNote(com.hive.messenger.directByteBuffer(message.payload))
        } catch (_: Exception) {
            return
        }
        val pcm = audio.pcm
        if (pcm.isEmpty()) return
        val sampleRate = audio.sampleRate.toInt()
        val channels = audio.channels.toInt().coerceAtLeast(1)
        // PCM f32 [-1, 1] → 16-бит LE PCM для AudioTrack (интерлированные
        // каналы; для стерео микшируем в моно — AudioTrack настроен на MONO).
        val frames = pcm.size / channels
        val pcm16 = ShortArray(frames) { i ->
            var mixed = 0f
            for (c in 0 until channels) {
                mixed += pcm[i * channels + c]
            }
            val v = ((mixed / channels) * 32767f).toInt().coerceIn(-32768, 32767)
            v.toShort()
        }
        val bytes = ByteArray(pcm16.size * 2)
        for (i in pcm16.indices) {
            val s = pcm16[i].toInt()
            bytes[i * 2] = (s and 0xFF).toByte()
            bytes[i * 2 + 1] = ((s shr 8) and 0xFF).toByte()
        }
        val minBuf = AudioTrack.getMinBufferSize(
            sampleRate,
            AudioFormat.CHANNEL_OUT_MONO,
            AudioFormat.ENCODING_PCM_16BIT,
        )
        val bufferSize = maxOf(minBuf, bytes.size)
        val newTrack = try {
            AudioTrack(
                AudioManager.STREAM_MUSIC,
                sampleRate,
                AudioFormat.CHANNEL_OUT_MONO,
                AudioFormat.ENCODING_PCM_16BIT,
                bufferSize,
                AudioTrack.MODE_STREAM,
            )
        } catch (_: Exception) {
            return
        }
        if (newTrack.state != AudioTrack.STATE_INITIALIZED) {
            newTrack.release()
            return
        }
        track = newTrack
        playing = true
        newTrack.play()
        // Пишем весь буфер (MODE_STREAM блокирует до записи всего объёма).
        newTrack.write(bytes, 0, bytes.size)
        // Длительность = кадры × каналы / частота дискретизации (сек).
        val durationMs = (pcm.size.toLong() * 1000L) / (sampleRate.toLong() * channels)
        // Асинхронный стоп: отложенный вызов в корутине UI-потока.
        kotlinx.coroutines.MainScope().launch {
            kotlinx.coroutines.delay(durationMs + 100)
            stopPlayback()
        }
    }

    Row(verticalAlignment = Alignment.CenterVertically) {
        IconButton(onClick = { togglePlay() }) {
            Icon(
                if (playing) Icons.Filled.Stop else Icons.Filled.Mic,
                contentDescription = stringResource(
                    if (playing) R.string.voice_play_stop_button else R.string.voice_play_button
                ),
                tint = contentColor,
            )
        }
        Spacer(modifier = Modifier.width(4.dp))
        Text(
            text = stringResource(R.string.voice_note_content, durationSec),
            style = MaterialTheme.typography.bodyLarge,
            color = contentColor,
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
 * Пузырь медиа-сообщения (фото/файл, spec §4.3): для фото — thumbnail
 * (декодируется из payload ядра/Android) с размером; для файла — иконка и
 * подпись с размером. Payload фото — сжатые байты (JPEG/PNG); декодируется
 * [BitmapFactory] с inSampleSize для экономии памяти.
 */
@Composable
private fun MediaBubble(
    message: StoredMessage,
    isPhoto: Boolean,
    contentColor: androidx.compose.ui.graphics.Color,
    onPhotoClick: () -> Unit = {},
) {
    val sizeKb = message.payload.size / 1024
    if (isPhoto) {
        val photo = remember(message.id, message.payload) {
            unpackPhotoPayload(message.payload)
        }
        // Декодируем thumbnail: небольшой размер, чтобы не грузить память.
        val thumbnail = remember(message.id, photo.image) {
            decodePhotoThumbnail(photo.image)
        }
        Column {
            if (thumbnail != null) {
                Image(
                    bitmap = thumbnail.asImageBitmap(),
                    contentDescription = stringResource(R.string.photo_open_fullscreen),
                    contentScale = ContentScale.Crop,
                    modifier = Modifier
                        .width(220.dp)
                        .height(160.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .clickable { onPhotoClick() },
                )
            } else {
                Box(
                    modifier = Modifier
                        .size(72.dp)
                        .clip(RoundedCornerShape(8.dp))
                        .background(MaterialTheme.colorScheme.surfaceVariant)
                        .clickable { onPhotoClick() },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(
                        Icons.Filled.Image,
                        contentDescription = stringResource(R.string.photo_open_fullscreen),
                        tint = contentColor,
                    )
                }
            }
            if (photo.caption.isNotEmpty()) {
                Spacer(modifier = Modifier.height(6.dp))
                Text(
                    text = photo.caption,
                    style = MaterialTheme.typography.bodyLarge,
                    color = contentColor,
                )
            }
        }
    } else {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                Icons.Filled.AttachFile,
                contentDescription = stringResource(R.string.attach_file_button),
                tint = contentColor,
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = stringResource(R.string.file_message_content, sizeKb.toString()),
                style = MaterialTheme.typography.bodyLarge,
                color = contentColor,
            )
        }
    }
}

/** Декодирует фото-payload в thumbnail Bitmap (умеренный размер, ~256 px
 *  по длинной стороне). Возвращает null, если payload не является
 *  изображением или декодирование не удалось. */
private fun decodePhotoThumbnail(payload: ByteArray): android.graphics.Bitmap? {
    if (payload.isEmpty()) return null
    // Первый проход: узнаём размеры без декодирования пикселей.
    val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(payload, 0, payload.size, opts)
    if (opts.outWidth <= 0 || opts.outHeight <= 0) return null
    // inSampleSize: уменьшаем до ~256 px по длинной стороне.
    val maxSide = maxOf(opts.outWidth, opts.outHeight)
    var sampleSize = 1
    while (maxSide / sampleSize > 256) {
        sampleSize *= 2
    }
    val decodeOpts = BitmapFactory.Options().apply {
        inSampleSize = sampleSize
        inMutable = false
    }
    return try {
        BitmapFactory.decodeByteArray(payload, 0, payload.size, decodeOpts)
    } catch (_: Exception) {
        null
    }
}

private fun decodePhotoForViewer(payload: ByteArray): android.graphics.Bitmap? {
    if (payload.isEmpty()) return null
    val opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(payload, 0, payload.size, opts)
    if (opts.outWidth <= 0 || opts.outHeight <= 0) return null
    var sampleSize = 1
    while (maxOf(opts.outWidth, opts.outHeight) / sampleSize > 2048) sampleSize *= 2
    val decodeOpts = BitmapFactory.Options().apply {
        inSampleSize = sampleSize
        inMutable = false
    }
    return try {
        BitmapFactory.decodeByteArray(payload, 0, payload.size, decodeOpts)
    } catch (_: Exception) {
        null
    }
}

/**
 * Индикатор статуса (раздел 5.5): ✓ — транспорт принял сообщение (ждём ACK),
 * ✓✓ — подтверждена доставка, ✓✓ (акцентный) — подтверждено прочтение.
 */
@Composable
private fun DeliveryStatusIcon(
    status: com.hive.messenger.core.DeliveryStatus,
    contentColor: androidx.compose.ui.graphics.Color,
) {
    val text = when (status) {
        com.hive.messenger.core.DeliveryStatus.QUEUED -> "…"
        com.hive.messenger.core.DeliveryStatus.SENDING -> "↗"
        com.hive.messenger.core.DeliveryStatus.SENT -> "✓"
        com.hive.messenger.core.DeliveryStatus.DELIVERED -> "✓✓"
        com.hive.messenger.core.DeliveryStatus.READ -> "✓✓"
        com.hive.messenger.core.DeliveryStatus.FAILED -> "!"
    }
    val color = when (status) {
        com.hive.messenger.core.DeliveryStatus.QUEUED ->
            contentColor.copy(alpha = 0.7f)
        com.hive.messenger.core.DeliveryStatus.SENDING ->
            contentColor
        com.hive.messenger.core.DeliveryStatus.SENT ->
            contentColor.copy(alpha = 0.7f)
        com.hive.messenger.core.DeliveryStatus.DELIVERED ->
            contentColor
        com.hive.messenger.core.DeliveryStatus.READ ->
            MaterialTheme.colorScheme.primary
        com.hive.messenger.core.DeliveryStatus.FAILED ->
            MaterialTheme.colorScheme.error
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
    return java.time.Instant.ofEpochSecond(epochSeconds.toLong())
        .atZone(java.time.ZoneId.systemDefault())
        .format(java.time.format.DateTimeFormatter.ofPattern("HH:mm"))
}

private fun copyMessageText(context: Context, text: String) {
    val clipboard = context.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager
    clipboard?.setPrimaryClip(ClipData.newPlainText("Roy message", text))
}

/**
 * Поле ввода сообщения в стиле Telegram (DESIGN.md §5): скруглённое поле,
 * кнопки прикрепления фото/файла, кнопка микрофона (запись голосовой
 * заметки) и круглая кнопка отправки. При записи кнопка становится «стоп»
 * (отправка), поле ввода скрыто.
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
    onSendPhotos: (List<ByteArray>, String) -> Boolean,
    onSendFile: (ByteArray) -> Boolean,
    canCaptureVideo: Boolean,
    onSendVideo: () -> Unit,
    moderationBlocked: Boolean = false,
) {
    val haptic = LocalHapticFeedback.current
    val context = LocalContext.current

    val coroutineScope = rememberCoroutineScope()
    var pendingPhotos by remember { mutableStateOf<List<PendingPhoto>>(emptyList()) }

    // Мультивыбор без фиксированного числа: общий лимит исходников 50 МиБ.
    val photoPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.PickMultipleVisualMedia(),
    ) { uris ->
        coroutineScope.launch {
            val currentTotal = pendingPhotos.sumOf { it.originalBytes }
            var total = currentTotal
            var skippedForLimit = false
            val loaded = withContext(Dispatchers.IO) {
                val result = mutableListOf<PendingPhoto>()
                for (uri in uris) {
                    val raw = readBytes(context, uri)
                    if (raw.isEmpty()) continue
                    if (total + raw.size > MAX_PHOTO_SOURCE_TOTAL_BYTES) {
                        skippedForLimit = true
                        continue
                    }
                    total += raw.size
                    result += PendingPhoto(preparePhotoForSend(raw), raw.size)
                }
                result
            }
            pendingPhotos = pendingPhotos + loaded
            if (skippedForLimit) {
                Toast.makeText(
                    context,
                    context.getString(R.string.photo_batch_limit),
                    Toast.LENGTH_LONG,
                ).show()
            }
        }
    }
    // Выбор файла: SAF GetContent (без разрешения READ_EXTERNAL_STORAGE).
    val filePicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.GetContent(),
    ) { uri ->
        uri?.let { onSendFile(readBytes(context, it)) }
    }
    var attachMenuExpanded by remember { mutableStateOf(false) }
    var emojiPickerVisible by remember { mutableStateOf(false) }
    val sendCurrent: () -> Unit = send@{
        if (moderationBlocked) return@send
        if (pendingPhotos.isNotEmpty()) {
            if (onSendPhotos(pendingPhotos.map { it.bytes }, value)) {
                pendingPhotos = emptyList()
                onValueChange("")
            }
        } else {
            onSend()
        }
    }

    Column(
        modifier = Modifier
            .fillMaxWidth()
            .padding(horizontal = 12.dp, vertical = 8.dp),
    ) {
    if (pendingPhotos.isNotEmpty()) {
        PendingPhotosRow(
            photos = pendingPhotos,
            onRemove = { index -> pendingPhotos = pendingPhotos.filterIndexed { i, _ -> i != index } },
        )
    }
    Row(
        modifier = Modifier.fillMaxWidth(),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Одна кнопка вложения: фото, файл и видео выбираются из меню.
        // Скрыта во время записи.
        if (!recording) {
            Box {
                IconButton(
                    onClick = { attachMenuExpanded = true },
                    enabled = !moderationBlocked,
                ) {
                    Icon(
                        Icons.Filled.AttachFile,
                        contentDescription = stringResource(R.string.attach_menu_button),
                    )
                }
                DropdownMenu(
                    expanded = attachMenuExpanded,
                    onDismissRequest = { attachMenuExpanded = false },
                ) {
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.attach_photo_button)) },
                        leadingIcon = { Icon(Icons.Filled.Image, contentDescription = null) },
                        onClick = {
                            attachMenuExpanded = false
                            photoPicker.launch(
                                PickVisualMediaRequest(
                                    ActivityResultContracts.PickVisualMedia.ImageOnly
                                )
                            )
                        },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.attach_file_button)) },
                        leadingIcon = {
                            Icon(Icons.Filled.AttachFile, contentDescription = null)
                        },
                        onClick = {
                            attachMenuExpanded = false
                            filePicker.launch("*/*")
                        },
                    )
                    DropdownMenuItem(
                        text = { Text(stringResource(R.string.video_record_button)) },
                        leadingIcon = { Icon(Icons.Filled.Videocam, contentDescription = null) },
                        enabled = canCaptureVideo,
                        onClick = {
                            attachMenuExpanded = false
                            onSendVideo()
                        },
                    )
                }
            }
        }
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
                    text = stringResource(R.string.voice_recording_seconds, recordingSeconds),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                )
            }
        } else {
            Box(modifier = Modifier.weight(1f)) {
                OutlinedTextField(
                    value = value,
                    onValueChange = onValueChange,
                    enabled = !moderationBlocked,
                    modifier = Modifier
                        .fillMaxWidth(),
                    placeholder = { Text(stringResource(R.string.message_input_hint)) },
                    singleLine = true,
                    shape = RoundedCornerShape(24.dp),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = Color.Transparent,
                        unfocusedBorderColor = Color.Transparent,
                        disabledBorderColor = Color.Transparent,
                        focusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                        unfocusedContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                        disabledContainerColor = MaterialTheme.colorScheme.surfaceContainerHigh,
                    ),
                    trailingIcon = {
                        IconButton(
                            onClick = { emojiPickerVisible = true },
                            enabled = !moderationBlocked,
                        ) {
                            Icon(
                                Icons.Filled.EmojiEmotions,
                                contentDescription = stringResource(R.string.emoji_picker_button),
                            )
                        }
                    },
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Send),
                    keyboardActions = KeyboardActions(onSend = {
                        if (!moderationBlocked) sendCurrent()
                    }),
                )
            }
        }
        Spacer(modifier = Modifier.width(8.dp))
        // Одна круглая кнопка действия: при пустом поле — микрофон, при
        // введённом тексте — отправка, во время записи — стоп/отправка.
        when {
            recording -> Button(
                onClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    onToggleRecording()
                },
                shape = CircleShape,
                contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
                modifier = Modifier.size(48.dp),
                colors = ButtonDefaults.buttonColors(
                    containerColor = MaterialTheme.colorScheme.error,
                    contentColor = MaterialTheme.colorScheme.onError,
                ),
            ) {
                Icon(
                    Icons.Filled.Stop,
                    contentDescription = stringResource(R.string.voice_stop_button),
                )
            }

            value.isNotBlank() || pendingPhotos.isNotEmpty() -> Button(
                onClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    sendCurrent()
                },
                shape = CircleShape,
                contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
                modifier = Modifier.size(48.dp),
                enabled = !moderationBlocked,
            ) {
                Icon(
                    Icons.AutoMirrored.Filled.Send,
                    contentDescription = stringResource(R.string.send_button),
                )
            }

            else -> Button(
                onClick = {
                    haptic.performHapticFeedback(HapticFeedbackType.TextHandleMove)
                    onToggleRecording()
                },
                enabled = canRecord && !moderationBlocked,
                shape = CircleShape,
                contentPadding = androidx.compose.foundation.layout.PaddingValues(0.dp),
                modifier = Modifier.size(48.dp),
            ) {
                Icon(
                    Icons.Filled.Mic,
                    contentDescription = stringResource(R.string.voice_record_button),
                )
            }
        }
    }
    }
    if (emojiPickerVisible) {
        EmojiPickerDialog(
            onPick = { emoji ->
                onValueChange(value + emoji)
                emojiPickerVisible = false
            },
            onDismiss = { emojiPickerVisible = false },
        )
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun EmojiPickerDialog(
    onPick: (String) -> Unit,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.emoji_picker_title)) },
        text = {
            LazyVerticalGrid(
                columns = GridCells.Fixed(6),
                modifier = Modifier
                    .fillMaxWidth()
                    .height(240.dp),
                horizontalArrangement = Arrangement.spacedBy(4.dp),
                verticalArrangement = Arrangement.spacedBy(4.dp),
            ) {
                gridItems(TEXT_EMOJIS) { emoji ->
                    Text(
                        text = emoji,
                        style = MaterialTheme.typography.headlineSmall,
                        textAlign = TextAlign.Center,
                        modifier = Modifier
                            .fillMaxWidth()
                            .combinedClickable(
                                onClick = { onPick(emoji) },
                                onLongClick = {},
                            )
                            .padding(vertical = 6.dp),
                    )
                }
            }
        },
        confirmButton = {
            TextButton(onClick = onDismiss) {
                Text(stringResource(R.string.reaction_close))
            }
        },
    )
}

@Composable
private fun PendingPhotosRow(photos: List<PendingPhoto>, onRemove: (Int) -> Unit) {
    LazyRow(
        modifier = Modifier
            .fillMaxWidth()
            .padding(bottom = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp),
    ) {
        itemsIndexed(photos) { index, pending ->
            val photo = pending.bytes
            Box(
                modifier = Modifier
                    .size(72.dp)
                    .clip(RoundedCornerShape(10.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant),
            ) {
                val thumb = remember(photo) { decodePhotoThumbnail(photo) }
                if (thumb != null) {
                    Image(
                        bitmap = thumb.asImageBitmap(),
                        contentDescription = null,
                        contentScale = ContentScale.Crop,
                        modifier = Modifier.fillMaxSize(),
                    )
                }
                IconButton(
                    onClick = { onRemove(index) },
                    modifier = Modifier
                        .align(Alignment.TopEnd)
                        .size(28.dp)
                        .background(Color(0x99000000), CircleShape),
                ) {
                    Icon(
                        Icons.Filled.Close,
                        contentDescription = stringResource(R.string.photo_remove),
                        tint = Color.White,
                        modifier = Modifier.size(16.dp),
                    )
                }
            }
        }
    }
}

/** Читает содержимое [uri] в байты (для выбранных фото/файлов). Пустой
 *  массив, если прочитать не удалось. */
private fun readBytes(context: android.content.Context, uri: Uri): ByteArray =
    try {
        context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: ByteArray(0)
    } catch (_: Exception) {
        ByteArray(0)
    }

/** До 1,5 МБ исходник отправляется как есть. Большее фото уменьшается до
 *  1600 px и сжимается в JPEG с потолком ~840 КБ; если декодировать не удалось — возвращаем оригинал
 *  (его допустимый размер ограничен общим лимитом подборки 50 МиБ). */
private fun preparePhotoForSend(raw: ByteArray): ByteArray {
    if (raw.isEmpty() || raw.size <= PHOTO_COMPRESS_THRESHOLD_BYTES) return raw
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(raw, 0, raw.size, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return raw
    var sampleSize = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / sampleSize > 3200) sampleSize *= 2
    var bitmap = try {
        BitmapFactory.decodeByteArray(
            raw,
            0,
            raw.size,
            BitmapFactory.Options().apply { inSampleSize = sampleSize },
        )
    } catch (_: Exception) {
        null
    } ?: return raw
    val maxSide = maxOf(bitmap.width, bitmap.height)
    if (maxSide > 1600) {
        val scaled = Bitmap.createScaledBitmap(
            bitmap,
            maxOf(1, bitmap.width * 1600 / maxSide),
            maxOf(1, bitmap.height * 1600 / maxSide),
            true,
        )
        if (scaled !== bitmap) bitmap.recycle()
        bitmap = scaled
    }
    val output = ByteArrayOutputStream()
    var quality = 90
    try {
        while (true) {
            output.reset()
            bitmap.compress(android.graphics.Bitmap.CompressFormat.JPEG, quality, output)
            if (output.size() <= MAX_PHOTO_OUTPUT_BYTES || quality <= 45 && bitmap.width <= 320) break
            if (quality > 45) {
                quality -= 5
            } else {
                val next = Bitmap.createScaledBitmap(
                    bitmap,
                    maxOf(1, bitmap.width * 3 / 4),
                    maxOf(1, bitmap.height * 3 / 4),
                    true,
                )
                if (next !== bitmap) bitmap.recycle()
                bitmap = next
                quality = 85
            }
        }
    } catch (_: Exception) {
        return raw
    } finally {
        if (!bitmap.isRecycled) bitmap.recycle()
    }
    return if (output.size() > 0) output.toByteArray() else raw
}
