package com.hive.messenger.transport

import android.util.Base64
import com.hive.messenger.diagnostics.DiagLog
import com.hive.messenger.directByteBuffer
import com.hive.messenger.core.IdentityKeyPair
import com.hive.messenger.core.decodeMessage
import com.hive.messenger.core.padInternetFrame
import com.hive.messenger.core.parseWssRelayList
import com.hive.messenger.core.relayDeviceId
import com.hive.messenger.core.relayTopicId
import com.hive.messenger.core.signRelayAuth
import com.hive.messenger.core.unpadInternetFrame
import com.hive.messenger.core.wssKeepaliveIntervalMs
import com.hive.messenger.core.wssSendJitterMs
import com.hive.messenger.core.wssRetryDelayMs
import org.json.JSONObject
import java.security.SecureRandom
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicBoolean

/**
 * Настоящий WSS-клиент релея Roy (этап 5).
 *
 * TLS проверяет системное доверие Android к публичным CA; сам клиент не
 * принимает самоподписанные сертификаты и не отключает проверку. Серверный
 * TLS завершает Nginx, поэтому здесь только `wss://` и никакого `ws://`.
 * Приватные ключи не передаются: на challenge уходит только Ed25519+ML-DSA
 * proof. Полезная нагрузка уже зашифрована Roy-ядром и дополнительно
 * упакована в padded-кадры.
 */
class PermanentSendException(message: String) : Exception(message)

// Практический предел application-payload до base64/JSON. Relay принимает
// до 196608 байт, но padded-кадр ограничен 262144 байтами: JSON-обёртка
// publish + base64262076 и topic занимают 64 байта. 196500 оставляет запас.
internal const val MAX_WSS_PUBLISH_PAYLOAD_BYTES = 196_500
private const val WSS_CHUNK_INTERVAL_MS = 50L

internal fun isRelayPayloadSizeValid(size: Int): Boolean =
    size in 1..MAX_WSS_PUBLISH_PAYLOAD_BYTES

class WssTransport(
    relayUrls: List<String>,
    private val keyPair: IdentityKeyPair,
) : Transport {
    constructor(relayUrl: String, keyPair: IdentityKeyPair) : this(listOf(relayUrl), keyPair)

    override val id: String = "wss"

    private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())
    private val random = SecureRandom()
    private var sendScheduler = newSendScheduler()
    private val pendingSends = java.util.concurrent.ConcurrentHashMap.newKeySet<PendingSend>()
    private val pendingUploads = java.util.concurrent.ConcurrentHashMap.newKeySet<ChunkedUpload>()
    private val chunkAssembler = WssChunkAssembler()
    private val publishAckLock = Any()
    private val publishAckBatches = ArrayDeque<PublishBatch>()

    private class PublishBatch(
        val data: ByteArray,
        val expected: Int,
        var acknowledged: Int = 0,
        var mailboxAll: Boolean = true,
    )

    private fun registerPublishBatch(data: ByteArray, count: Int): PublishBatch {
        val batch = PublishBatch(data, count)
        synchronized(publishAckLock) { publishAckBatches.addLast(batch) }
        return batch
    }

    private fun discardPublishBatch(batch: PublishBatch) {
        synchronized(publishAckLock) { publishAckBatches.remove(batch) }
    }

    private fun clearPublishBatches() {
        synchronized(publishAckLock) { publishAckBatches.clear() }
    }

    private fun newSendScheduler() = Executors.newSingleThreadScheduledExecutor { runnable ->
        Thread(runnable, "RoyWssSend").apply { isDaemon = true }
    }
    private val endpoints = try {
        parseWssRelayList(relayUrls)
    } catch (_: Exception) {
        emptyList()
    }
    private val reconnectLock = Any()
    private var currentEndpointIndex = 0
    private var reconnectAttempts = 0
    private var reconnectScheduled = false
    @Volatile
    private var started = false

    @Volatile
    private var authenticated = false

    @Volatile
    private var socket: WreqSocket? = null

    @Volatile
    private var pendingPingNonce: String? = null

    private var onMessageReceived: ((ByteArray) -> Unit)? = null
    private var onPublishAcknowledged: ((ByteArray, Boolean) -> Unit)? = null
    private var onStartSuccess: (() -> Unit)? = null
    private var onStartError: ((Exception) -> Unit)? = null
    private val desiredTopics = linkedSetOf<String>()
    private val subscribedTopics = linkedSetOf<String>()

    override fun setOnMessageReceived(handler: (ByteArray) -> Unit) {
        onMessageReceived = handler
    }

    override fun setOnPublishAcknowledged(handler: ((ByteArray, Boolean) -> Unit)?) {
        onPublishAcknowledged = handler
    }

    /** Topics текущего открытого чата и личного DM-адреса этого устройства. */
    fun setTopics(topics: Set<String>) {
        synchronized(desiredTopics) {
            desiredTopics.clear()
            desiredTopics.addAll(topics)
        }
        if (authenticated) reconcileSubscriptions()
    }

    override fun start(onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        if (started) return
        if (endpoints.isEmpty()) {
            onError(Exception("Relay list must contain valid public wss:// endpoints"))
            return
        }
        onStartSuccess = onSuccess
        onStartError = onError
        started = true
        // stop() завершает executor; повторный start после ручного
        // переключения транспорта обязан иметь живой планировщик.
        if (sendScheduler.isShutdown) sendScheduler = newSendScheduler()
        currentEndpointIndex = 0
        reconnectAttempts = 0
        openCurrentEndpoint()
    }

    private fun openCurrentEndpoint() {
        val endpoint = endpoints.getOrNull(currentEndpointIndex) ?: return
        val portNumber = endpoint.port.toInt()
        val port = if (portNumber == 443) "" else ":$portNumber"
        val url = "wss://${endpoint.host}$port${endpoint.path}"
        try {
            val candidate = WreqSocket(url, listener)
            socket = candidate
            candidate.start()
            DiagLog.i(TAG, "connecting host=${endpoint.host} port=${endpoint.port}")
        } catch (e: Exception) {
            handleConnectionFailure(null, Exception("WSS native socket start failed"))
        }
    }

    override fun isRunning(): Boolean = started && authenticated && socket != null

    override fun stop() {
        started = false
        authenticated = false
        pendingPingNonce = null
        synchronized(reconnectLock) { reconnectScheduled = false }
        synchronized(subscribedTopics) { subscribedTopics.clear() }
        val current = socket
        socket = null
        sendScheduler.shutdownNow()
        // shutdownNow() выбрасывает отложенный jitter-кадр. Без callback
        // ChatState навсегда оставил бы transportSendInFlight=true и перестал
        // бы дренировать outbox. Завершаем каждую такую отправку ошибкой;
        // once-флаг не даст двойного callback, если задача уже выполнялась.
        pendingSends.toList().forEach {
            it.fail(Exception("WSS stopped before queued send"))
        }
        pendingUploads.toList().forEach {
            it.fail(Exception("WSS stopped during chunked upload"))
        }
        try {
            current?.close(1000, "stop")
            current?.cancel()
        } catch (_: Exception) {
        }
        DiagLog.i(TAG, "stopped")
    }

    /** Закрывает текущую попытку, переключает endpoint и планирует reconnect
     *  по WSS-расписанию. Старые callback'и игнорируются по identity сокета. */
    private fun handleConnectionFailure(webSocket: WreqSocket?, reason: Exception) {
        if (webSocket != null && socket !== webSocket) return
        synchronized(reconnectLock) {
            if (!started) return
            authenticated = false
            pendingPingNonce = null
            // Relay хранит подписки только в рамках соединения. После
            // reconnect (в т.ч. на другой endpoint) нужно отправить subscribe
            // заново, иначе received-кадры больше не придут.
            synchronized(subscribedTopics) { subscribedTopics.clear() }
            clearPublishBatches()
            socket = null
            reconnectAttempts += 1
            if (endpoints.size > 1) {
                currentEndpointIndex = (currentEndpointIndex + 1) % endpoints.size
            }
            val sample = random.nextInt().toUShort()
            val delay = wssRetryDelayMs(reconnectAttempts.toUInt(), sample, true)?.toLong()
                ?: 15_000L
            DiagLog.w(
                TAG,
                "connection failed (${reason.javaClass.simpleName}); retry ${delay}ms endpoint=$currentEndpointIndex",
            )
            mainHandler.post { onStartError?.invoke(reason) }
            if (reconnectScheduled) return
            reconnectScheduled = true
            try {
                sendScheduler.schedule({
                    synchronized(reconnectLock) {
                        reconnectScheduled = false
                        if (!started || socket != null) return@synchronized
                        openCurrentEndpoint()
                    }
                }, delay, TimeUnit.MILLISECONDS)
            } catch (_: Exception) {
                reconnectScheduled = false
            }
        }
    }

    private fun onAuthenticated() {
        authenticated = true
        pendingPingNonce = null
        reconnectAttempts = 0
        DiagLog.i(TAG, "authenticated")
        reconcileSubscriptions()
        scheduleHeartbeat()
        mainHandler.post { if (authenticated) onStartSuccess?.invoke() }
    }

    private fun scheduleHeartbeat() {
        if (!authenticated) return
        val interval = wssKeepaliveIntervalMs(random.nextInt().toUInt()).toLong()
        sendScheduler.schedule({
            val current = socket
            if (!isRunning() || current == null) return@schedule
            val nonce = ByteArray(16)
            random.nextBytes(nonce)
            val nonceB64 = Base64.encodeToString(nonce, Base64.NO_WRAP)
            pendingPingNonce = nonceB64
            val plain = JSONObject()
                .put("type", "ping")
                .put("nonce", nonceB64)
                .toString()
                .toByteArray(Charsets.UTF_8)
            val frame = try {
                padInternetFrame(directByteBuffer(plain))
            } catch (_: Exception) {
                return@schedule
            }
            if (!current.send(frame)) return@schedule
            DiagLog.d(TAG, "heartbeat sent")
            sendScheduler.schedule({
                if (authenticated && socket === current && pendingPingNonce == nonceB64) {
                    pendingPingNonce = null
                    DiagLog.w(TAG, "heartbeat timeout: session assumed throttled")
                    current.cancel()
                    handleConnectionFailure(current, Exception("WSS heartbeat timeout"))
                }
            }, HEARTBEAT_TIMEOUT_MS, TimeUnit.MILLISECONDS)
        }, interval, TimeUnit.MILLISECONDS)
    }

    private fun reconcileSubscriptions() {
        val wanted = synchronized(desiredTopics) { desiredTopics.toSet() }
        val current = synchronized(subscribedTopics) { subscribedTopics.toSet() }
        for (topic in wanted - current) sendSubscribe(topic, true)
        for (topic in current - wanted) sendSubscribe(topic, false)
    }

    private fun sendSubscribe(topic: String, subscribe: Boolean) {
        if (!authenticated) return
        val plain = JSONObject()
            .put("type", if (subscribe) "subscribe" else "unsubscribe")
            .put("topic", topic)
            .toString()
            .toByteArray(Charsets.UTF_8)
        val frame = try {
            padInternetFrame(directByteBuffer(plain))
        } catch (_: Exception) {
            DiagLog.w(TAG, "subscribe frame padding failed")
            return
        }
        val accepted = socket?.send(frame) ?: false
        if (accepted) {
            synchronized(subscribedTopics) {
                if (subscribe) subscribedTopics.add(topic) else subscribedTopics.remove(topic)
            }
        }
        DiagLog.i(TAG, if (subscribe) "subscribe sent" else "unsubscribe sent")
    }

    override fun send(data: ByteArray, onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        val current = socket
        if (!isRunning() || current == null) {
            onError(Exception("WSS session not authenticated"))
            return
        }
        val topic = try {
            val message = decodeMessage(data)
            relayTopicId(message.recipient)
        } catch (e: Exception) {
            onError(Exception("WSS topic derivation failed"))
            return
        }
        if (data.isEmpty() || data.size > WssChunking.MAX_TRANSFER_BYTES) {
            // Слишком большое даже для chunked-передачи сообщение не
            // отправится повтором: явно FAILED, без вечного SENT.
            onError(PermanentSendException("WSS payload size out of bounds"))
            return
        }
        if (!isRelayPayloadSizeValid(data.size)) {
            sendChunked(data, topic, current, onSuccess, onError)
            return
        }
        val payload = Base64.encodeToString(data, Base64.NO_WRAP)
        val plain = JSONObject()
            .put("type", "publish")
            .put("topic", topic)
            .put("payload", payload)
            .toString()
            .toByteArray(Charsets.UTF_8)
        val frame = try {
            padInternetFrame(directByteBuffer(plain))
        } catch (e: Exception) {
            onError(Exception("WSS frame padding failed"))
            return
        }
        val jitterMs = wssSendJitterMs(random.nextInt().toUInt()).toLong()
        val pending = PendingSend(
            webSocket = current,
            frame = frame,
            jitterMs = jitterMs,
            ackBatch = registerPublishBatch(data, 1),
            onSuccess = onSuccess,
            onError = onError,
        )
        pendingSends.add(pending)
        try {
            sendScheduler.schedule(pending, jitterMs, TimeUnit.MILLISECONDS)
        } catch (e: java.util.concurrent.RejectedExecutionException) {
            pending.fail(Exception("WSS send scheduler stopped"))
        }
    }

    private inner class PendingSend(
        private val webSocket: WreqSocket,
        private val frame: ByteArray,
        private val jitterMs: Long,
        private val ackBatch: PublishBatch,
        private val onSuccess: () -> Unit,
        private val onError: (Exception) -> Unit,
    ) : Runnable {
        private val settled = AtomicBoolean(false)

        override fun run() {
            try {
                if (settled.get()) return
                if (!isRunning() || socket !== webSocket) {
                    fail(Exception("WSS session closed before send"))
                } else if (webSocket.send(frame)) {
                    if (settled.compareAndSet(false, true)) {
                        DiagLog.i(TAG, "publish queued bytes=${frame.size} jitter=${jitterMs}ms")
                        mainHandler.post(onSuccess)
                    }
                } else {
                    fail(Exception("WSS socket closed"))
                }
            } catch (e: Exception) {
                fail(Exception("WSS send failed: ${e.javaClass.simpleName}"))
            } finally {
                pendingSends.remove(this)
            }
        }

        fun fail(error: Exception) {
            discardPublishBatch(ackBatch)
            if (settled.compareAndSet(false, true)) {
                pendingSends.remove(this)
                mainHandler.post { onError(error) }
            }
        }
    }

    /** Большое зашифрованное сообщение — серия padded publish. Пауза 50 ms
     *  держит темп ниже лимита relay (50 команд/с) и оставляет место ping. */
    private fun sendChunked(
        data: ByteArray,
        topic: String,
        current: WreqSocket,
        onSuccess: () -> Unit,
        onError: (Exception) -> Unit,
    ) {
        val digest = WssChunking.digest(data)
        val count = WssChunking.chunkCount(data.size)
        val upload = ChunkedUpload(
            webSocket = current,
            topic = topic,
            data = data,
            digest = digest,
            count = count,
            ackBatch = registerPublishBatch(data, count),
            jitterMs = wssSendJitterMs(random.nextInt().toUInt()).toLong(),
            onSuccess = onSuccess,
            onError = onError,
        )
        pendingUploads.add(upload)
        try {
            sendScheduler.schedule(upload, upload.jitterMs, TimeUnit.MILLISECONDS)
        } catch (_: java.util.concurrent.RejectedExecutionException) {
            upload.fail(Exception("WSS send scheduler stopped"))
        }
    }

    private inner class ChunkedUpload(
        private val webSocket: WreqSocket,
        private val topic: String,
        private val data: ByteArray,
        private val digest: ByteArray,
        private val count: Int,
        private val ackBatch: PublishBatch,
        val jitterMs: Long,
        private val onSuccess: () -> Unit,
        private val onError: (Exception) -> Unit,
    ) : Runnable {
        private val settled = AtomicBoolean(false)
        private var index = 0

        override fun run() {
            try {
                if (settled.get()) return
                if (!isRunning() || socket !== webSocket) {
                    fail(Exception("WSS session closed during chunked upload"))
                    return
                }
                val chunk = WssChunking.buildChunk(data, digest, index)
                val payload = Base64.encodeToString(chunk, Base64.NO_WRAP)
                val plain = JSONObject()
                    .put("type", "publish")
                    .put("topic", topic)
                    .put("payload", payload)
                    .toString()
                    .toByteArray(Charsets.UTF_8)
                val frame = padInternetFrame(directByteBuffer(plain))
                if (!webSocket.send(frame)) {
                    fail(Exception("WSS socket closed during chunked upload"))
                    return
                }
                index += 1
                if (index >= count) {
                    if (settled.compareAndSet(false, true)) {
                        pendingUploads.remove(this)
                        DiagLog.i(TAG, "chunked publish queued bytes=${data.size} chunks=$count")
                        mainHandler.post(onSuccess)
                    }
                } else {
                    try {
                        sendScheduler.schedule(this, WSS_CHUNK_INTERVAL_MS, TimeUnit.MILLISECONDS)
                    } catch (_: java.util.concurrent.RejectedExecutionException) {
                        fail(Exception("WSS send scheduler stopped during chunked upload"))
                    }
                }
            } catch (e: Throwable) {
                fail(Exception("WSS chunk send failed: ${e.javaClass.simpleName}"))
            }
        }

        fun fail(error: Exception) {
            discardPublishBatch(ackBatch)
            if (settled.compareAndSet(false, true)) {
                pendingUploads.remove(this)
                mainHandler.post { onError(error) }
            }
        }
    }

    private val listener = object : WreqSocket.Listener {
        override fun onOpen(webSocket: WreqSocket) {
            if (webSocket !== socket) return
            DiagLog.i(TAG, "TLS/WebSocket established")
        }

        override fun onMessage(webSocket: WreqSocket, text: String) {
            if (webSocket !== socket) return
            val obj = try {
                JSONObject(text)
            } catch (_: Exception) {
                DiagLog.w(TAG, "invalid text control frame")
                return
            }
            when (obj.optString("type")) {
                "challenge" -> handleChallenge(webSocket, obj)
                "auth_ok" -> onAuthenticated()
                "error" -> {
                    DiagLog.w(TAG, "relay error ${obj.optString("message").take(160)}")
                    webSocket.close(1008, "relay rejected")
                }
            }
        }

        override fun onMessage(webSocket: WreqSocket, bytes: ByteArray) {
            if (webSocket !== socket) return
            val plain = try {
                unpadInternetFrame(directByteBuffer(bytes))
            } catch (_: Exception) {
                DiagLog.w(TAG, "invalid padded server frame")
                return
            }
            val obj = try {
                JSONObject(String(plain, Charsets.UTF_8))
            } catch (_: Exception) {
                DiagLog.w(TAG, "invalid server JSON frame")
                return
            }
            when (obj.optString("type")) {
                "message" -> {
                    val raw = try {
                        Base64.decode(obj.getString("payload"), Base64.DEFAULT)
                    } catch (_: Exception) {
                        null
                    }
                    if (raw != null) {
                        val assembled = chunkAssembler.accept(raw)
                        if (assembled != null) {
                            DiagLog.i(TAG, "message received bytes=${assembled.size}")
                            onMessageReceived?.invoke(assembled)
                        } else if (WssChunking.hasMagic(raw)) {
                            DiagLog.d(TAG, "chunk received bytes=${raw.size}")
                        }
                    }
                }
                "subscribed", "unsubscribed" -> DiagLog.d(TAG, "subscription acknowledged")
                "published" -> {
                    val mailboxStored = obj.optBoolean("mailbox", false)
                    DiagLog.d(
                        TAG,
                        if (mailboxStored) "publish acknowledged; mailbox accepted"
                        else "publish acknowledged",
                    )
                    val completed = synchronized(publishAckLock) {
                        val batch = publishAckBatches.firstOrNull()
                        if (batch == null) {
                            null
                        } else {
                            batch.acknowledged += 1
                            batch.mailboxAll = batch.mailboxAll && mailboxStored
                            if (batch.acknowledged >= batch.expected) {
                                publishAckBatches.removeFirst()
                                batch
                            } else {
                                null
                            }
                        }
                    }
                    if (completed != null) {
                        val data = completed.data
                        val mailboxAll = completed.mailboxAll
                        mainHandler.post {
                            onPublishAcknowledged?.invoke(data, mailboxAll)
                        }
                    }
                }
                "pong" -> {
                    val nonce = obj.optString("nonce")
                    if (nonce.isNotEmpty() && nonce == pendingPingNonce) {
                        pendingPingNonce = null
                        DiagLog.d(TAG, "heartbeat acknowledged")
                        scheduleHeartbeat()
                    }
                }
                "error" -> DiagLog.w(TAG, "relay command error ${obj.optString("message").take(160)}")
            }
        }

        override fun onClosing(webSocket: WreqSocket, code: Int, reason: String) {
            if (webSocket !== socket) return
            authenticated = false
            pendingPingNonce = null
            webSocket.close(1000, null)
            DiagLog.i(TAG, "server closing code=$code")
        }

        override fun onClosed(webSocket: WreqSocket, code: Int, reason: String) {
            if (webSocket !== socket) return
            authenticated = false
            pendingPingNonce = null
            DiagLog.i(TAG, "closed code=$code")
            handleConnectionFailure(webSocket, Exception("WSS closed code=$code"))
        }

        override fun onFailure(webSocket: WreqSocket, t: Throwable) {
            if (webSocket !== socket) return
            handleConnectionFailure(
                webSocket,
                Exception("WSS failure: ${t.javaClass.simpleName}"),
            )
        }
    }

    private fun handleChallenge(webSocket: WreqSocket, obj: JSONObject) {
        try {
            val nonce = Base64.decode(obj.getString("nonce"), Base64.DEFAULT)
            val proof = signRelayAuth(
                keyPair,
                endpoints[currentEndpointIndex].host,
                directByteBuffer(nonce),
            )
            val auth = JSONObject()
                .put("type", "auth")
                .put("device_id", relayDeviceId(directByteBuffer(keyPair.publicKey)))
                .put("x25519_public", Base64.encodeToString(keyPair.publicKey, Base64.NO_WRAP))
                .put("ed25519_public", Base64.encodeToString(keyPair.publicSigningKey, Base64.NO_WRAP))
                .put("mldsa_public", Base64.encodeToString(keyPair.publicSigningKeyPq, Base64.NO_WRAP))
                .put("proof", JSONObject()
                    .put("ed25519_signature", Base64.encodeToString(proof.ed25519Signature, Base64.NO_WRAP))
                    .put("mldsa_signature", Base64.encodeToString(proof.mldsaSignature, Base64.NO_WRAP)))
                .toString()
            if (!webSocket.send(auth)) {
                handleConnectionFailure(webSocket, Exception("WSS auth send failed"))
            } else {
                DiagLog.i(TAG, "auth sent")
            }
        } catch (e: Exception) {
            DiagLog.e(TAG, "challenge processing failed ${e.javaClass.simpleName}")
            handleConnectionFailure(webSocket, Exception("WSS challenge processing failed"))
            webSocket.close(1008, "auth failed")
        }
    }

    companion object {
        private const val TAG = "RoyWss"
        private const val HEARTBEAT_TIMEOUT_MS = 15_000L
    }
}
