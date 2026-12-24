package com.hive.messenger.ui.chat

import android.graphics.BitmapFactory
import android.media.AudioFormat
import android.media.AudioManager
import android.media.AudioTrack
import android.net.Uri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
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
import androidx.compose.foundation.lazy.LazyRow
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.AttachFile
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.Mic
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
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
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
import com.hive.messenger.core.GroupVault
import com.hive.messenger.core.Message
import com.hive.messenger.core.MessageType
import com.hive.messenger.core.PersistentOutbox
import com.hive.messenger.core.Dedup
import com.hive.messenger.core.Priority
import com.hive.messenger.core.Storage
import com.hive.messenger.core.StoredMessage
import com.hive.messenger.core.Route
import com.hive.messenger.core.TransportAvailability
import com.hive.messenger.core.buildDeliveryAckMessage
import com.hive.messenger.core.buildDirectMessage
import com.hive.messenger.core.buildEpochSecretMessage
import com.hive.messenger.core.buildFileMessage
import com.hive.messenger.core.buildGroupKeyRotatePayload
import com.hive.messenger.core.buildPhotoMessage
import com.hive.messenger.core.buildReactionMessage
import com.hive.messenger.core.buildVideoMessage
import com.hive.messenger.core.decryptMessage
import com.hive.messenger.core.decryptMessagePayload
import com.hive.messenger.core.decodeMessage
import com.hive.messenger.core.decodeVoiceNote
import com.hive.messenger.core.deriveGroupKey
import com.hive.messenger.core.deriveGroupKeyPq
import com.hive.messenger.core.unwrapGroupSecretForMember
import com.hive.messenger.core.deriveDmKeyEcdhPair
import com.hive.messenger.core.deriveDmKeyHybridPair
import com.hive.messenger.core.wrapGroupSecretForMember
import com.hive.messenger.core.deriveSharedSecret
import com.hive.messenger.core.deriveGroupPeerId
import com.hive.messenger.dmAddress
import com.hive.messenger.parseDmAddress
import com.hive.messenger.core.deliveryAckAckedId
import com.hive.messenger.core.deliveryAckIsRead
import com.hive.messenger.core.parseEpochSecret
import com.hive.messenger.core.parseReaction
import com.hive.messenger.core.EpochSecretInput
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
import com.hive.messenger.core.DagStore
import com.hive.messenger.core.DagEvent
import com.hive.messenger.core.DagEventInput
import com.hive.messenger.core.DagEventKind
import com.hive.messenger.core.DagManifest
import com.hive.messenger.core.MembershipLog
import com.hive.messenger.core.SenderKeysStore
import com.hive.messenger.core.SenderKeyDistributionInput
import com.hive.messenger.core.SenderMessageContext
import com.hive.messenger.core.EncryptSenderMessageInput
import com.hive.messenger.core.DecryptSenderMessageInput
import com.hive.messenger.core.buildDagEvent
import com.hive.messenger.core.buildDagSyncMessage
import com.hive.messenger.core.buildSenderKeyDistributionMessage
import com.hive.messenger.core.decodeMembershipPayload
import com.hive.messenger.core.decodeMembershipVotePayload
import com.hive.messenger.core.membershipPayloadFor
import com.hive.messenger.core.membershipVotePayloadFor
import com.hive.messenger.core.missingEvents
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
import com.hive.messenger.core.encryptMessage
import com.hive.messenger.core.encryptMessagePayload
import com.hive.messenger.core.generateGroupEpochSecret
import com.hive.messenger.core.mlKemEncapsulate
import com.hive.messenger.core.mlKemDecapsulate
import com.hive.messenger.core.parseGroupKeyRotatePayload
import com.hive.messenger.core.route
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import com.hive.messenger.ui.video.VideoCaptureScreen
import com.hive.messenger.transport.Transport
import androidx.compose.foundation.Image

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
    private val senderKeysStore: SenderKeysStore? = null,
    private val keystoreEncrypt: (ByteArray) -> ByteArray = { it },
    private val keystoreDecrypt: (ByteArray) -> ByteArray = { it },
) {
    /** Group-scoped peer_id этого устройства: зависит от device public key и
     *  chatId (spec §26.2). Без ключей identity пустой — отправка fail-closed. */
    val selfPeerId: String = try {
        identityKeyPair?.let {
            deriveGroupPeerId(chatId, java.nio.ByteBuffer.wrap(it.publicKey))
        } ?: ""
    } catch (_: Exception) {
        ""
    }
    /** DM-адрес устройства — X25519 public key в hex, независим от группы. */
    val selfDmAddress: String = identityKeyPair?.let { dmAddress(it.publicKey) } ?: ""

    /** Уведомление о приёме DM (id, sender): DmState обновляет открытую
     *  ленту. Устанавливается MainActivity; null, если DM-UI не активен. */
    var dmListener: ((dmId: String, sender: String) -> Unit)? = null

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
    var draft by mutableStateOf("")
        private set

    // --- Шифрование (spec §7) ---

    /** Ключ группы: выводится из (group_id, epoch, password) из [GroupVault].
     *  null, если группа не сохранена в хранилище (нет ключа — нет шифрования).
     *  uniffi 0.33: Vec<u8> (возврат) → ByteArray; &[u8] (параметр) → ByteBuffer.
     *  Конвертируем ByteArray → ByteBuffer при вызове encrypt/decrypt.
     *  Кэш сбрасывается при смене эпохи ([invalidateGroupKey]). */
    private var groupKeyCache: ByteArray? = null

    private val groupKey: ByteArray?
        get() = groupKeyCache ?: computeGroupKey().also { groupKeyCache = it }

    private fun computeGroupKey(): ByteArray? {
        val creds = try {
            groupVault?.get(chatId)
        } catch (_: Exception) {
            null
        } ?: return null
        // PQ-группа (этап B): если в vault есть секрет эпохи — ключ
        // выводится из (password ‖ pq_secret), иначе (старая группа) —
        // только из пароля.
        return if (creds.pqSecret.isNotEmpty()) {
            try {
                deriveGroupKeyPq(
                    creds.password,
                    chatId,
                    creds.epoch.toUInt(),
                    java.nio.ByteBuffer.wrap(creds.pqSecret),
                )
            } catch (_: Exception) {
                null
            }
        } else {
            try {
                deriveGroupKey(chatId, creds.epoch.toUInt(), creds.password)
            } catch (_: Exception) {
                null
            }
        }
    }

    /** Сбрасывает кэш ключа группы: при смене эпохи ([MessageType.GROUP_KEY_ROTATE])
     *  старый ключ уже не подходит, новый выводится лениво при следующем обращении. */
    private fun invalidateGroupKey() {
        groupKeyCache = null
    }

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
                java.nio.ByteBuffer.wrap(blob),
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
                java.nio.ByteBuffer.wrap(peerKeys.mlkemPublic)
            )
            val wrapped = wrapSenderKeyForMember(
                java.nio.ByteBuffer.wrap(key),
                java.nio.ByteBuffer.wrap(encapsulated.sharedSecret),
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

    /** Шифрует сообщение личным sender key и подписывает авторство Ed25519 +
     *  ML-DSA. Без ключа/ошибки AEAD или подписи — null (fail-closed). */
    private fun encryptForSend(message: Message): Message? {
        val epoch = currentEpoch() ?: return null
        if (selfPeerId.isEmpty() || message.sender != selfPeerId) return null
        val keyPair = identityKeyPair ?: return null
        val key = ensureOwnSenderKey(epoch) ?: return null
        return try {
            val packet = encryptSenderMessage(
                EncryptSenderMessageInput(
                    context = senderMessageContext(message, epoch),
                    plaintext = message.payload,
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
                    return message.copy(payload = plain, sizeBytes = plain.size.toULong())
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
                java.nio.ByteBuffer.wrap(keystoreEncrypt(pqSecret)),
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
            java.nio.ByteBuffer.wrap(publicKey)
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
                java.nio.ByteBuffer.wrap(mySecret),
                java.nio.ByteBuffer.wrap(peerKeys.x25519Public),
            )
        } catch (_: Exception) {
            null
        } ?: return null
        val myPublic = identityKeyPair?.publicKey ?: return null
        return if (peerKeys.mlkemPublic.isEmpty()) {
            // Старый участник (обмен v1): только ECDH-ключ, без PQ.
            try {
                deriveDmKeyEcdhPair(
                    java.nio.ByteBuffer.wrap(classical),
                    java.nio.ByteBuffer.wrap(myPublic),
                    java.nio.ByteBuffer.wrap(peerKeys.x25519Public),
                )
            } catch (_: Exception) {
                null
            }
        } else {
            try {
                deriveDmKeyHybridPair(
                    java.nio.ByteBuffer.wrap(classical),
                    java.nio.ByteBuffer.wrap(pqSecret),
                    java.nio.ByteBuffer.wrap(myPublic),
                    java.nio.ByteBuffer.wrap(peerKeys.x25519Public),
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
                    java.nio.ByteBuffer.wrap(mySecret),
                    java.nio.ByteBuffer.wrap(peerKeys.x25519Public),
                )
            } catch (_: Exception) {
                return null
            }
            val key = try {
                deriveDmKeyEcdhPair(
                    java.nio.ByteBuffer.wrap(classical),
                    java.nio.ByteBuffer.wrap(myPublic),
                    java.nio.ByteBuffer.wrap(peerKeys.x25519Public),
                )
            } catch (_: Exception) {
                return null
            }
            return Pair(null, key)
        }
        val enc = try {
            mlKemEncapsulate(java.nio.ByteBuffer.wrap(peerKeys.mlkemPublic))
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
        val body = try {
            encryptMessagePayload(message, java.nio.ByteBuffer.wrap(key))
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
                    java.nio.ByteBuffer.wrap(identityKeyPair!!.secretKemSeed),
                    java.nio.ByteBuffer.wrap(ct),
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
                java.nio.ByteBuffer.wrap(bodyPacket),
                message.id,
                java.nio.ByteBuffer.wrap(key),
            )
        } catch (_: Exception) {
            return null
        }
        val sizeBytes = plainPayload.size.toULong()
        return message.copy(payload = plainPayload, sizeBytes = sizeBytes)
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
    private fun enqueue(message: Message): Boolean {
        val nowSec = System.currentTimeMillis() / 1000
        // Шифрование ключом группы (spec §7): payload заменяется зашифрованным
        // пакетом, метаданные (id, sender, recipient) остаются открытыми для
        // mesh-маршрутизации и дедупликации.
        val encrypted = encryptForSend(message) ?: return false
        // Очередь store-and-forward (spec §5.1): push с явными событиями
        // drop_oldest; молчаливое удаление запрещено. PersistentOutbox.push
        // может бросить исключение (uniffi Result → throws).
        try {
            val dropped = outbox.push(encrypted)
            if (dropped.isNotEmpty()) {
                dropNotice = dropped.first()
            }
        } catch (_: Exception) {
            // Ошибка записи очереди — сообщение не потеряно (осталось в
            // ленте как исходящее), но не будет отправлено. Этап 1: допустимо.
            return false
        }
        // Сообщение сразу в ленте (исходящее) — статус доставки появится
        // позже (этап 2: delivered_to). В ленту сохраняем ОРИГИНАЛ (открытый
        // payload), а не зашифрованный — UI показывает текст пользователю.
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
        return true
    }

    /** Уникальный id сообщения на основе времени и размера ленты. */
    private fun nextMessageId(): String =
        "msg-${System.currentTimeMillis() / 1000}-${messages.value.size}"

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
    fun sendPhoto(payload: ByteArray): Boolean {
        if (payload.isEmpty()) return false
        val message = try {
            buildPhotoMessage(nextMessageId(), selfPeerId, chatId, payload)
        } catch (_: Exception) {
            return false
        }
        return enqueue(message)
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
    fun sendDm(peer: String, payload: ByteArray): Boolean {
        if (payload.isEmpty()) return false
        val message = try {
            buildDirectMessage(nextMessageId(), selfDmAddress, peer, payload)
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
            val dropped = outbox.push(encrypted)
            if (dropped.isNotEmpty()) {
                dropNotice = dropped.first()
            }
        } catch (_: Exception) {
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
        val availability = TransportAvailability(
            ble = transport?.isRunning() == true,
            wifiDirect = wifiTransport?.isRunning() == true,
            wifiAware = false,
            gateway = false,
        )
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
        val bleTransport = transport
        val wifiTransportRef = wifiTransport
        // Маршрутизация по доступным транспортам (spec §4.2, §4.3).
        val availability = TransportAvailability(
            ble = bleTransport?.isRunning() == true,
            wifiDirect = wifiTransportRef?.isRunning() == true,
            wifiAware = false,
            gateway = false,
        )
        while (true) {
            // Peek: смотрим, что следующее в очереди, не удаляя.
            val message = try {
                outbox.nextToSend() ?: return
            } catch (_: Exception) {
                return
            }
            val route = route(message, availability)
            // Выбор транспорта с фолбэком: high → BLE (фолбэк Wi-Fi Direct),
            // bulk → Wi-Fi Direct (фолбэк BLE). Если оба недоступны — выходим,
            // сообщение остаётся в очереди (store-and-forward).
            val target = when (route) {
                is Route.Ble -> {
                    if (bleTransport != null && bleTransport.isRunning()) {
                        bleTransport
                    } else if (wifiTransportRef != null && wifiTransportRef.isRunning()) {
                        wifiTransportRef // фолбэк: high через Wi-Fi Direct
                    } else {
                        return // нет транспорта — сообщение в очереди
                    }
                }
                is Route.WifiDirect -> {
                    if (wifiTransportRef != null && wifiTransportRef.isRunning()) {
                        wifiTransportRef
                    } else if (bleTransport != null && bleTransport.isRunning()) {
                        bleTransport // фолбэк: bulk через BLE
                    } else {
                        return // нет транспорта — сообщение в очереди
                    }
                }
                is Route.Relay -> {
                    // TODO: relay через gateway (этап 3). Пока — Wi-Fi Direct
                    // или выходим, если недоступен.
                    if (wifiTransportRef != null && wifiTransportRef.isRunning()) {
                        wifiTransportRef
                    } else {
                        return
                    }
                }
                is Route.VideoBlocked -> {
                    // Видео заблокировано: нет Wi-Fi Direct и gateway.
                    // Показываем диалог отмены; сообщение остаётся в очереди.
                    videoBlocked = true
                    return
                }
            }
            // Маршрут найден и транспорт доступен — удаляем из очереди и отправляем.
            try {
                outbox.popNext() // удаляем то, что только что прочитали (peek)
            } catch (_: Exception) {
                return
            }
            try {
                target.send(encodeMessage(message), {}, { _ -> })
            } catch (_: Exception) {
                // Ошибка отправки — сообщение потеряно из очереди (в этапе 3
                // это допустимо; offline-очередь при ошибке — этап 3, релей).
                continue
            }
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
            return
        }
        // Личное сообщение (spec §7): маршрутизируется в [DirectMessageStore]
        // по recipient == selfPeerId, а не в групповую ленту. Дешифруется
        // ключом пары (не ключом группы) — поэтому проверка DM идёт ДО
        // group-key расшифровки.
        if (raw.messageType == MessageType.DIRECT) {
            if (alreadySeen(raw.id)) return
            if (selfDmAddress.isEmpty() || raw.recipient != selfDmAddress) return
            if (handleIncomingDm(raw)) {
                rememberSeen(raw.id)
            }
            return
        }
        // Секрет эпохи группы (welcome-звезда, этап B / §24): служебное
        // сообщение. Payload НЕ шифруется ключом группы (защищён ML-KEM:
        // ciphertext + wrapped), поэтому обрабатывается ДО group-key
        // расшифровки. Дешифруем ML-KEM ciphertext своим приватным seed,
        // распаковываем секрет эпохи и сохраняем pq_secret в vault.
        if (raw.messageType == MessageType.EPOCH_SECRET) {
            if (alreadySeen(raw.id)) return
            handleEpochSecret(raw)
            rememberSeen(raw.id)
            return
        }
        // Синхронизация DAG (этап 16, spec §23.7): манифест владения или
        // досылка событий (анти-entropy). Payload НЕ шифруется ключом группы
        // (содержимое — подписанные события + хеши манифеста), поэтому
        // обрабатывается ДО group-key расшифровки.
        if (raw.messageType == MessageType.DAG_SYNC) {
            if (alreadySeen(raw.id)) return
            handleDagSync(raw)
            rememberSeen(raw.id)
            return
        }
        // Обмен публичными ключами — self-signed public keys; не шифруется
        // group key, иначе новый участник не смог бы получить ключи.
        if (raw.messageType == MessageType.PUBLIC_KEY_EXCHANGE) {
            if (alreadySeen(raw.id)) return
            handlePublicKeyExchange(raw)
            rememberSeen(raw.id)
            return
        }
        // SenderKeyDistribution защищён ML-KEM и подписью; обработка до
        // дедупликации: при неудаче повторная доставка должна быть возможна.
        if (raw.messageType == MessageType.SENDER_KEY_DISTRIBUTION) {
            if (alreadySeen(raw.id)) return
            if (handleSenderKeyDistribution(raw)) {
                rememberSeen(raw.id)
            }
            return
        }
        // Дешифрование ключом группы (spec §7): payload восстанавливается.
        // При ошибке (нет ключа, повреждён пакет) сообщение отбрасывается —
        // зашифрованный payload без ключа нечитаем.
        val message = tryDecrypt(raw) ?: return
        // Дедупликация только после успешной аутентификации/расшифровки:
        // недоставленное из-за отсутствия ключа сообщение не должно
        // блокировать повторную доставку.
        if (!rememberSeen(raw.id)) return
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
        sendDeliveryAck(message.id, message.sender)
    }

    /** Переводит исходное сообщение в статус DELIVERED (✓ → ✓✓): обновляет
     *  хранилище и ленту для групповых сообщений; для DM — статус в
     *  [DirectMessageStore]. Если сообщение не найдено (например, пришло из
     *  другого чата) — тихий пропуск; ошибка не критична для UX. */
    private fun markDelivered(messageId: String) {
        try {
            storage.setDeliveryStatus(messageId, DeliveryStatus.DELIVERED)
        } catch (_: Exception) {
            // Группового сообщения нет — возможно, это DM. Обновим DM-хранилище.
        }
        // Обновляем статус из реестра подтверждений (spec §5.5).
        val newStatus = getDeliveryStatus(messageId)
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

    /** Применяет ротацию ключа группы ([MessageType.GROUP_KEY_ROTATE],
     *  spec §3, §7): извлекает новую эпоху из payload, сохраняет её в
     *  [GroupVault] (set_epoch) и сбрасывает кэш ключа — новый ключ
     *  выводится лениво при следующем обращении. Payload невалиден или
     *  эпоха не больше текущей — тихий пропуск (сообщение отбрасывается выше). */
    private fun applyGroupKeyRotate(message: Message) {
        if (selfPeerId.isEmpty() || message.sender !in members.value) return
        val epoch = try {
            parseGroupKeyRotatePayload(java.nio.ByteBuffer.wrap(message.payload))
        } catch (_: Exception) {
            null
        } ?: return
        // Эпоха монотонно растёт: применяем только более новую (защита от
        // дубликатов/перестановки — старая эпоха не откатывает состояние).
        val creds = try {
            groupVault?.get(chatId)
        } catch (_: Exception) {
            null
        }
        if (creds != null && creds.epoch >= epoch) {
            return
        }
        try {
            groupVault?.setEpoch(chatId, epoch)
        } catch (_: Exception) {
            return
        }
        invalidateGroupKey()
        senderKeySharedWith = emptySet()
        senderKeySharedEpoch = null
        if (selfPeerId in members.value) {
            ensureOwnSenderKey(epoch)
        }
    }

    /** Обрабатывает обмен публичными ключами ([MessageType.PUBLIC_KEY_EXCHANGE],
     *  этап B): извлекает полный публичный набор ключей отправителя из payload
     *  формата v2 (X25519 + ML-KEM + Ed25519 + ML-DSA) и сохраняет в
     *  [IdentityStore]. Формат v1 (только X25519, без PQ) сохраняется через
     *  [IdentityStore.savePeerKey] — обратная совместимость. Payload невалиден
     *  или нет [IdentityStore] — тихий пропуск. */
    /** Обрабатывает секрет эпохи группы ([MessageType.EPOCH_SECRET],
      *  welcome-звезда, этап B / §24): дешифрует ML-KEM ciphertext своим
      *  приватным seed, распаковывает секрет эпохи под общий ML-KEM секрет
      *  и сохраняет pq_secret в [GroupVault]. После этого ключ группы
      *  выводится как PQ. Невалидный payload или ошибка — тихий пропуск
      *  (сообщение не сохраняется). */
    private fun handleEpochSecret(message: Message) {
        // Ключи отправителя: подпись проверяется по сохранённым ключам,
        // установленным через подписанный обмен ключей (PUBLIC_KEY_EXCHANGE).
        // Нет ключей отправителя —fail-closed: секрет не проверяем, не
        // принимаем (подмена pq_secret невозможна).
        val senderKeys = try {
            identityStore?.getGroupPeerPublicKeys(chatId, message.sender)
        } catch (_: Exception) {
            null
        } ?: return
        val parsed = try {
            parseEpochSecret(
                message,
                java.nio.ByteBuffer.wrap(senderKeys.ed25519Public),
                java.nio.ByteBuffer.wrap(senderKeys.mldsaPublic),
            )
        } catch (_: Exception) {
            null
        } ?: return
        // Проверяем соответствие группы и эпохи: секрет адресован этой группе
        // и текущей эпохе (иначе — не применяем).
        val creds = try {
            groupVault?.get(chatId)
        } catch (_: Exception) {
            null
        } ?: return
        if (parsed.groupId != chatId || parsed.epoch != creds.epoch) return
        val secretKemSeed = identityKeyPair?.secretKemSeed ?: return
        // Дешифруем ML-KEM ciphertext своим приватным seed → общий секрет.
        // mlKemDecapsulate возвращает ByteArray (не Record).
        val sharedSecret = try {
            mlKemDecapsulate(
                java.nio.ByteBuffer.wrap(secretKemSeed),
                java.nio.ByteBuffer.wrap(parsed.kemCiphertext),
            )
        } catch (_: Exception) {
            return
        }
        // Распаковываем секрет эпохи под общий ML-KEM секрет.
        val secret = try {
            unwrapGroupSecretForMember(
                java.nio.ByteBuffer.wrap(parsed.wrapped),
                java.nio.ByteBuffer.wrap(sharedSecret),
                chatId,
                creds.epoch.toUInt(),
            )
        } catch (_: Exception) {
            return
        }
        // Сохраняем pq_secret в vault; сбрасываем кэш ключа — следующий
        // вывод ключа группы будет PQ.
        try {
            groupVault?.setPqSecret(chatId, java.nio.ByteBuffer.wrap(secret))
        } catch (_: Exception) {
            return
        }
        invalidateGroupKey()
    }

    private fun handlePublicKeyExchange(message: Message) {
        val store = identityStore ?: return
        val parsed = try {
            parsePublicKeyExchange(java.nio.ByteBuffer.wrap(message.payload))
        } catch (_: Exception) {
            null
        } ?: return
        val keys = parsed.publicKeys
        if (keys.x25519Public.size != 32) return
        // Привязка ключа к group-scoped peer_id: нельзя сохранить ключи
        // одного устройства под чужим автором сообщения.
        val expectedPeerId = try {
            deriveGroupPeerId(chatId, java.nio.ByteBuffer.wrap(keys.x25519Public))
        } catch (_: Exception) {
            return
        }
        if (expectedPeerId != message.sender) return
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
        try {
            store.saveGroupPeerPublicKeys(chatId, message.sender, fullKeys)
            store.saveDmPeerPublicKeys(dmKeys)
            if (message.sender in members.value) {
                currentEpoch()?.let { ensureOwnSenderKey(it) }
            }
        } catch (_: Exception) {
            // Ошибка сохранения: ключ не сохранён; DM с этим участником
            // не будет зашифрован (ECDH невозможен без ключа партнёра).
        }
    }

    /** Принимает SenderKeyDistribution: проверяет подпись/принадлежность
     *  отправителю, ML-KEM-декапсулирует общий секрет и распаковывает sender
     *  key. Ключ сохраняется только после всех проверок (fail-closed). */
    private fun handleSenderKeyDistribution(message: Message): Boolean {
        if (message.recipient != selfPeerId || selfPeerId.isEmpty()) return false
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
                java.nio.ByteBuffer.wrap(senderKeys.ed25519Public),
                java.nio.ByteBuffer.wrap(senderKeys.mldsaPublic),
            )
        } catch (_: Exception) {
            null
        } ?: return false
        if (parsed.groupId != chatId || parsed.senderPeerId != message.sender) return false
        if (parsed.epoch != epoch) return false
        val seed = identityKeyPair?.secretKemSeed ?: return false
        return try {
            val shared = mlKemDecapsulate(
                java.nio.ByteBuffer.wrap(seed),
                java.nio.ByteBuffer.wrap(parsed.kemCiphertext),
            )
            val senderKey = unwrapSenderKeyForMember(
                java.nio.ByteBuffer.wrap(parsed.wrappedSenderKey),
                java.nio.ByteBuffer.wrap(shared),
                chatId,
                parsed.epoch,
                parsed.senderPeerId,
            )
            senderKey.size == 32 && writeSenderKey(message.sender, parsed.epoch, senderKey)
        } catch (_: Exception) {
            false
        }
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

    /** Обрабатывает синхронизацию DAG ([MessageType.DAG_SYNC], этап 16,
     *  spec §23.7): извлекает события из payload, проверяет подписи по
     *  ключам автора из [IdentityStore] и вставляет их в [DagStore].
     *  Протокол анти-entropy: манифест → запрос отсутствующих id → досылка
     *  событий. Ответы не порождают новых манифестов, поэтому обмен
     *  завершается. Невалидный payload или ошибка — тихий пропуск. */
    private fun handleDagSync(message: Message) {
        val store = dagStore ?: return
        val parsed = try {
            parseDagSync(message)
        } catch (_: Exception) {
            null
        } ?: return
        if (parsed.groupId != chatId) return
        // Досылка событий: проверяем подписи по ключам автора из
        // IdentityStore и вставляем в DagStore.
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
                    java.nio.ByteBuffer.wrap(authorKeys.ed25519Public),
                    java.nio.ByteBuffer.wrap(authorKeys.mldsaPublic),
                )
            } catch (_: Exception) {
                false
            }
            if (!valid) continue
            try {
                store.insert(event)
            } catch (_: Exception) {
                // Ошибка вставки (дубликат, БД) — пропускаем.
            }
        }
        // Применяем membership-события с кворумом и обновляем состав (этап 17).
        applyPendingMembers()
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
    }

    /** Применяет membership-события с кворумом majority и обновляет состав
     *  группы (этап 17, spec §23.10). Вызывается после приёма DAG-событий
     *  и при открытии чата. Состав доступен через [members]. */
    fun applyPendingMembers() {
        val log = membershipLog ?: return
        val store = dagStore ?: return
        try {
            val before = try {
                log.state(chatId)
            } catch (_: Exception) {
                null
            }
            val state = log.applyPending(chatId)
            members.value = state.members
            val active = state.members.toSet()
            val applied = state.appliedEvents.toSet()
            // Для отображения берём тот же топологический порядок, что и ядро.
            val events = store.topologicalOrder(chatId) ?: emptyList()
            val votes = mutableMapOf<Pair<String, String>, Boolean>()
            for (event in events) {
                if (event.kind != DagEventKind.VOTE) continue
                val vote = try {
                    decodeMembershipVotePayload(java.nio.ByteBuffer.wrap(event.payload))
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
                if (event.kind != DagEventKind.JOIN &&
                    event.kind != DagEventKind.LEAVE &&
                    event.kind != DagEventKind.REMOVE
                ) continue
                val payload = try {
                    decodeMembershipPayload(java.nio.ByteBuffer.wrap(event.payload))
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
                val alreadyRotated = events.any { event ->
                    event.kind == DagEventKind.ROTATE &&
                        event.parents.any { parent -> parent in newApplied }
                }
                if (wasMember && newApplied.isNotEmpty() && !alreadyRotated) {
                    // Подтверждённый кворумом join/leave/remove: все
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
        if (kind != DagEventKind.JOIN &&
            kind != DagEventKind.LEAVE &&
            kind != DagEventKind.REMOVE
        ) return false
        val active = members.value.toSet()
        val selfIsMember = selfPeerId in active
        val allowed = when (kind) {
            DagEventKind.JOIN -> targetPeerId == selfPeerId && !selfIsMember || selfIsMember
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
                decodeMembershipPayload(java.nio.ByteBuffer.wrap(event.payload))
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

    /** Явный подписанный голос действующего участника по предложению.
     *  Повторный голос отклоняется до создания события. */
    fun voteMembership(proposalId: String, approve: Boolean): Boolean {
        val log = membershipLog ?: return false
        val store = dagStore ?: return false
        if (identityKeyPair == null) return false
        val events = try {
            store.eventsForGroup(chatId)
        } catch (_: Exception) {
            return false
        }
        val proposal = events.firstOrNull { it.eventId == proposalId } ?: return false
        if (proposal.kind != DagEventKind.JOIN &&
            proposal.kind != DagEventKind.LEAVE &&
            proposal.kind != DagEventKind.REMOVE
        ) return false
        val target = try {
            decodeMembershipPayload(java.nio.ByteBuffer.wrap(proposal.payload)).peerId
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
                decodeMembershipVotePayload(java.nio.ByteBuffer.wrap(event.payload))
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
        val pendingOwn = events.any { event ->
            if (event.eventId in applied) return@any false
            if (event.kind != DagEventKind.JOIN || event.author != selfPeerId) return@any false
            val payload = try {
                decodeMembershipPayload(java.nio.ByteBuffer.wrap(event.payload))
            } catch (_: Exception) {
                null
            }
            payload?.peerId == selfPeerId
        }
        if (!pendingOwn) {
            proposeMembership(DagEventKind.JOIN, selfPeerId)
        }
    }

    /** Отправляет манифест владения группы (список event_id, которыми
     *  владеет это устройство) всем участникам ([MessageType.DAG_SYNC],
     *  этап 16). Вызывается при открытии чата (анти-entropy: обмен
     *  манифестами при контакте). */
    fun sendDagManifest() {
        val store = dagStore ?: return
        val manifest = try {
            store.manifest(chatId)
        } catch (_: Exception) {
            null
        } ?: return
        val message = try {
            buildDagSyncMessage(
                nextMessageId(),
                selfPeerId,
                chatId,
                chatId,
                manifest.eventIds,
                emptyList(),
                emptyList(),
            )
        } catch (_: Exception) {
            return
        }
        try {
            outbox.push(message)
        } catch (_: Exception) {
            // Ошибка очереди — манифест не отправлен (повтор при следующем
            // контакте).
        }
        drain()
    }

    /** Отправляет недостающие DAG-события ([MessageType.DAG_SYNC]) по запросу
     *  участника [peer]: выбирает из [DagStore] события с указанными
     *  event_id и досылает. */
    fun sendDagSync(peer: String, eventIds: List<String>) {
        val store = dagStore ?: return
        val events = try {
            store.eventsByIds(eventIds).filter { it.groupId == chatId }
        } catch (_: Exception) {
            emptyList()
        }
        if (events.isEmpty()) return
        val message = try {
            buildDagSyncMessage(
                nextMessageId(),
                selfPeerId,
                peer,
                chatId,
                emptyList(),
                events,
                emptyList(),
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
        val message = try {
            buildDagSyncMessage(
                nextMessageId(),
                selfPeerId,
                peer,
                chatId,
                emptyList(),
                emptyList(),
                eventIds,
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
        var target = creds.epoch
        for (event in events) {
            if (event.kind != DagEventKind.ROTATE) continue
            val epoch = try {
                parseGroupKeyRotatePayload(java.nio.ByteBuffer.wrap(event.payload))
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
        invalidateGroupKey()
        senderKeySharedWith = emptySet()
        senderKeySharedEpoch = null
        if (selfPeerId in members.value) {
            ensureOwnSenderKey(target)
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

    /** Доставляет секрет эпохи группы участникам зашифрованным под их
     *  ML-KEM публичные ключи (звезда, этап B). Каждый участник получает
     *  отдельное сообщение [MessageType.EPOCH_SECRET], которое клиент
     *  обрабатывает в [handleEpochSecret], а не обычный DM. */
    private fun sendEpochSecretsToMembers() {
        val peers = try {
            identityStore?.listGroupPeers(chatId)
        } catch (_: Exception) {
            emptyList()
        } ?: emptyList()
        for (peer in peers) {
            if (peer != selfPeerId) {
                sendEpochSecretToPeer(peer)
            }
        }
    }

    /** Отправляет секрет эпохи группы одному участнику «звездой»
      *  ([MessageType.EPOCH_SECRET], welcome-звезда, этап B / §24).
      *
      *  Берёт pq_secret из [GroupVault] (если есть), инкапсулирует его под
      *  ML-KEM ключ участника и упаковывает секрет под общий ML-KEM секрет.
      *  Получатель дешифрует ciphertext своим приватным seed и распаковывает
      *  секрет — после этого он может вывести PQ-ключ группы сразу (а не
      *  ждать ближайшей ротации). Нет секрета или ML-KEM ключа участника —
      *  тихий пропуск (участник останется на классическом ключе до ротации). */
    private fun sendEpochSecretToPeer(peer: String) {
        val keyPair = identityKeyPair ?: return
        val creds = try {
            groupVault?.get(chatId)
        } catch (_: Exception) {
            null
        } ?: return
        // Нужен собственный pq_secret (иначе нечего раздавать).
        val epochSecret = creds.pqSecret
        if (epochSecret == null || epochSecret.isEmpty()) return
        val peerKeys = try {
            identityStore?.getGroupPeerPublicKeys(chatId, peer)
        } catch (_: Exception) {
            null
        } ?: return
        if (peerKeys.mlkemPublic.isEmpty()) return
        // Инкапсуляция под ML-KEM ключ участника → общий секрет + ciphertext.
        val memberSecret = try {
            mlKemEncapsulate(java.nio.ByteBuffer.wrap(peerKeys.mlkemPublic))
        } catch (_: Exception) {
            return
        }
        // Упаковка секрета эпохи под общий ML-KEM секрет.
        val wrapped = try {
            wrapGroupSecretForMember(
                java.nio.ByteBuffer.wrap(epochSecret),
                java.nio.ByteBuffer.wrap(memberSecret.sharedSecret),
                chatId,
                creds.epoch.toUInt(),
            )
        } catch (_: Exception) {
            return
        }
        val message = try {
            buildEpochSecretMessage(
                EpochSecretInput(
                    id = nextMessageId(),
                    sender = selfPeerId,
                    recipient = peer,
                    groupId = chatId,
                    epoch = creds.epoch,
                    kemCiphertext = memberSecret.ciphertext,
                    wrapped = wrapped,
                    signingKey = keyPair.secretSigningKey,
                    signingKeyPq = keyPair.secretSigningKeyPq,
                )
            )
        } catch (_: Exception) {
            return
        }
        // ВАЖНО (SECURITY_DEBT SD-1): НЕ шифруем ключом группы — новый
        // участник ещё не имеет pq_secret и выводит классический ключ,
        // наш PQ-ключ ему не подойдёт. Секрет защищён ML-KEM-обёрткой +
        // двойной подписью Ed25519/ML-DSA (проверяется получателем по
        // ключам отправителя из IdentityStore).
        try {
            outbox.push(message)
        } catch (_: Exception) {
            return
        }
        drain()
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
                java.nio.ByteBuffer.wrap(deviceSecret),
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
    senderKeysStore: SenderKeysStore? = null,
    keystoreEncrypt: (ByteArray) -> ByteArray = { it },
    keystoreDecrypt: (ByteArray) -> ByteArray = { it },
): ChatState {
    return remember(storage, chatId, transport, wifiTransport, outbox, dedup, groupVault, dmStore, identityStore, identityKeyPair, deliveryRegistry, dagStore, membershipLog, senderKeysStore) {
        ChatState(
            storage = storage,
            chatId = chatId,
            transport = transport,
            wifiTransport = wifiTransport,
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
fun ChatScreen(state: ChatState) {
    val context = LocalContext.current
    val listState = rememberLazyListState()
    val messages = state.messages.value
    val reactions = state.reactions.value

    // Состояние меню «Посмотрели» (spec §5.5): какое сообщение открыто в меню.
    var readPeersMessageId by remember { mutableStateOf<String?>(null) }
    // Состояние панели выбора реакции (spec §15.9): какое сообщение выбрано.
    var reactionTargetId by remember { mutableStateOf<String?>(null) }

    // Инициализация состава группы при открытии чата (этап 17): применяем
    // membership-события с кворумом и обновляем [ChatState.members].
    LaunchedEffect(state.chatId) {
        state.applyPendingMembers()
        state.proposeOwnJoinIfNeeded()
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
        // Индикатор состава группы (этап 17, spec §23.10): количество
        // участников из membership-лога. Показывается только если состав
        // известен (не пуст) и есть больше одного участника.
        val memberCount = state.members.value.size
        if (memberCount > 1) {
            MembersIndicator(memberCount)
        }
        MembershipPanel(state)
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
                        MessageBubble(
                            message = message,
                            isLastInSeries = isLastInSeries,
                            reactions = reactions[message.id] ?: emptyMap(),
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
            val isOutgoing = messages.any { it.id == messageId && it.direction == Direction.OUT }
            ReactionPickerDialog(
                isOutgoing = isOutgoing,
                onReaction = { emoji ->
                    state.sendReaction(messageId, emoji)
                    reactionTargetId = null
                },
                onRemoveReaction = {
                    state.removeReaction(messageId)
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
                onDismiss = { reactionTargetId = null },
            )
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
            onSendPhoto = state::sendPhoto,
            onSendFile = state::sendFile,
            canCaptureVideo = state.canCaptureVideo,
            onSendVideo = state::startVideoCapture,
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
private val QUICK_REACTIONS = listOf("👍", "❤️", "🔥", "😂", "😮", "😢")

/**
 * Панель выбора реакции (spec §15.9): набор эмодзи + действия. Открывается
 * по долгому нажатию на сообщение. Для исходящих — кнопка «Посмотрели»
 * (открывает список прочитавших).
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ReactionPickerDialog(
    isOutgoing: Boolean,
    onReaction: (String) -> Unit,
    onRemoveReaction: () -> Unit,
    onViewed: (() -> Unit)?,
    onDismiss: () -> Unit,
) {
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(stringResource(R.string.reaction_picker_title)) },
        text = {
            Column {
                // Ряд быстрых реакций.
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    QUICK_REACTIONS.forEach { emoji ->
                        Text(
                            text = emoji,
                            style = MaterialTheme.typography.headlineSmall,
                            modifier = Modifier
                                .combinedClickable(
                                    onClick = { onReaction(emoji) },
                                    onLongClick = {},
                                )
                                .padding(4.dp),
                        )
                    }
                }
                Spacer(modifier = Modifier.height(12.dp))
                // Снять реакцию.
                Text(
                    text = stringResource(R.string.reaction_remove),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.error,
                    modifier = Modifier
                        .combinedClickable(
                            onClick = onRemoveReaction,
                            onLongClick = {},
                        )
                        .padding(vertical = 4.dp),
                )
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
private fun ReactionChips(reactions: Map<String, String>) {
    // Группируем: emoji → количество участников.
    val counts = reactions.values.groupingBy { it }.eachCount()
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
        counts.forEach { (emoji, count) ->
            Row(
                modifier = Modifier
                    .clip(RoundedCornerShape(10.dp))
                    .background(MaterialTheme.colorScheme.surfaceVariant)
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
private fun MembershipPanel(state: ChatState) {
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
                        Text(stringResource(R.string.membership_remove_member, member))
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
    reactions: Map<String, String> = emptyMap(),
    onLongClick: () -> Unit = {},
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
                    MessageType.VOICE -> VoiceNoteBubble(message)
                    MessageType.PHOTO -> MediaBubble(message, isPhoto = true)
                    MessageType.FILE -> MediaBubble(message, isPhoto = false)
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
            // Реакции под пузырём (spec §15.9): эмодзи + счётчик участников.
            if (reactions.isNotEmpty()) {
                Spacer(modifier = Modifier.height(4.dp))
                ReactionChips(reactions = reactions)
            }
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
private fun VoiceNoteBubble(message: StoredMessage) {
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
            decodeVoiceNote(java.nio.ByteBuffer.wrap(message.payload))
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
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
        Spacer(modifier = Modifier.width(4.dp))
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
 * Пузырь медиа-сообщения (фото/файл, spec §4.3): для фото — thumbnail
 * (декодируется из payload ядра/Android) с размером; для файла — иконка и
 * подпись с размером. Payload фото — сжатые байты (JPEG/PNG); декодируется
 * [BitmapFactory] с inSampleSize для экономии памяти.
 */
@Composable
private fun MediaBubble(message: StoredMessage, isPhoto: Boolean) {
    val sizeKb = message.payload.size / 1024
    if (isPhoto) {
        // Декодируем thumbnail: небольшой размер, чтобы не грузить память.
        val thumbnail = remember(message.id, message.payload) {
            decodePhotoThumbnail(message.payload)
        }
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (thumbnail != null) {
                Image(
                    bitmap = thumbnail.asImageBitmap(),
                    contentDescription = stringResource(R.string.attach_photo_button),
                    contentScale = ContentScale.Crop,
                    modifier = Modifier
                        .size(120.dp)
                        .clip(RoundedCornerShape(8.dp)),
                )
                Spacer(modifier = Modifier.width(8.dp))
            } else {
                Icon(
                    Icons.Filled.Image,
                    contentDescription = stringResource(R.string.attach_photo_button),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
                Spacer(modifier = Modifier.width(8.dp))
            }
            Text(
                text = stringResource(R.string.photo_message_content, sizeKb),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    } else {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(
                Icons.Filled.AttachFile,
                contentDescription = stringResource(R.string.attach_file_button),
                tint = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            Spacer(modifier = Modifier.width(8.dp))
            Text(
                text = stringResource(R.string.file_message_content, sizeKb.toString()),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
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
    onSendPhoto: (ByteArray) -> Boolean,
    onSendFile: (ByteArray) -> Boolean,
    canCaptureVideo: Boolean,
    onSendVideo: () -> Unit,
) {
    val haptic = LocalHapticFeedback.current
    val context = LocalContext.current

    // Выбор фото: Photo Picker (без разрешения READ_MEDIA_IMAGES, Android
    // 13+; на старых версиях fallback через GetContent).
    val photoPicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.PickVisualMedia(),
    ) { uri ->
        uri?.let { onSendPhoto(readBytes(context, it)) }
    }
    // Выбор файла: SAF GetContent (без разрешения READ_EXTERNAL_STORAGE).
    val filePicker = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.GetContent(),
    ) { uri ->
        uri?.let { onSendFile(readBytes(context, it)) }
    }

    Row(
        modifier = Modifier
            .fillMaxWidth()
            .imePadding()
            .padding(horizontal = 12.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        // Кнопки прикрепления медиа (фото/файл). Скрыты во время записи.
        if (!recording) {
            IconButton(onClick = {
                photoPicker.launch(
                    PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly)
                )
            }) {
                Icon(
                    Icons.Filled.Image,
                    contentDescription = stringResource(R.string.attach_photo_button),
                )
            }
            IconButton(onClick = { filePicker.launch("*/*") }) {
                Icon(
                    Icons.Filled.AttachFile,
                    contentDescription = stringResource(R.string.attach_file_button),
                )
            }
            // Кнопка записи видео (spec §4.3): открывает экран записи.
            // Гаснет без разрешения CAMERA.
            IconButton(
                onClick = { onSendVideo() },
                enabled = canCaptureVideo,
            ) {
                Icon(
                    Icons.Filled.Videocam,
                    contentDescription = stringResource(R.string.video_record_button),
                )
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

/** Читает содержимое [uri] в байты (для выбранных фото/файлов). Пустой
 *  массив, если прочитать не удалось. */
private fun readBytes(context: android.content.Context, uri: Uri): ByteArray =
    try {
        context.contentResolver.openInputStream(uri)?.use { it.readBytes() } ?: ByteArray(0)
    } catch (_: Exception) {
        ByteArray(0)
    }
