package com.hive.messenger.transport

import android.util.Base64
import com.hive.messenger.diagnostics.DiagLog
import com.hive.messenger.directByteBuffer
import com.hive.messenger.core.IdentityKeyPair
import com.hive.messenger.core.decodeMessage
import com.hive.messenger.core.padInternetFrame
import com.hive.messenger.core.parseWssEndpoint
import com.hive.messenger.core.relayDeviceId
import com.hive.messenger.core.relayTopicId
import com.hive.messenger.core.signRelayAuth
import com.hive.messenger.core.unpadInternetFrame
import com.hive.messenger.core.wssKeepaliveIntervalMs
import com.hive.messenger.core.wssSendJitterMs
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString.Companion.toByteString
import org.json.JSONObject
import java.security.SecureRandom
import java.util.concurrent.Executors
import java.util.concurrent.TimeUnit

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
class WssTransport(
    private val relayUrl: String,
    private val keyPair: IdentityKeyPair,
) : Transport {
    override val id: String = "wss"

    private val mainHandler = android.os.Handler(android.os.Looper.getMainLooper())
    private val random = SecureRandom()
    private val sendScheduler = Executors.newSingleThreadScheduledExecutor { runnable ->
        Thread(runnable, "RoyWssSend").apply { isDaemon = true }
    }
    private val parsed = try {
        parseWssEndpoint(relayUrl)
    } catch (_: Exception) {
        null
    }
    private val client: OkHttpClient = OkHttpClient.Builder()
        .connectTimeout(15, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .writeTimeout(30, TimeUnit.SECONDS)
        // Автоматические redirect'ы могли бы увести с wss; управляем сами.
        .followRedirects(false)
        .followSslRedirects(false)
        .build()

    @Volatile
    private var started = false

    @Volatile
    private var authenticated = false

    @Volatile
    private var socket: WebSocket? = null

    @Volatile
    private var pendingPingNonce: String? = null

    private var onMessageReceived: ((ByteArray) -> Unit)? = null
    private var onStartSuccess: (() -> Unit)? = null
    private var onStartError: ((Exception) -> Unit)? = null
    private val desiredTopics = linkedSetOf<String>()
    private val subscribedTopics = linkedSetOf<String>()

    override fun setOnMessageReceived(handler: (ByteArray) -> Unit) {
        onMessageReceived = handler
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
        if (parsed == null) {
            onError(Exception("Relay URL must be a valid public wss:// endpoint"))
            return
        }
        onStartSuccess = onSuccess
        onStartError = onError
        started = true
        val request = Request.Builder().url(relayUrl).build()
        socket = client.newWebSocket(request, listener)
        DiagLog.i(TAG, "connecting host=${parsed.host} port=${parsed.port}")
    }

    override fun isRunning(): Boolean = started && authenticated && socket != null

    override fun stop() {
        started = false
        authenticated = false
        pendingPingNonce = null
        synchronized(subscribedTopics) { subscribedTopics.clear() }
        val current = socket
        socket = null
        sendScheduler.shutdownNow()
        try {
            current?.close(1000, "stop")
            current?.cancel()
        } catch (_: Exception) {
        }
        DiagLog.i(TAG, "stopped")
    }

    private fun failStart(reason: Exception) {
        started = false
        authenticated = false
        DiagLog.w(TAG, "connection failed: ${reason.javaClass.simpleName}")
        mainHandler.post { if (!started) onStartError?.invoke(reason) }
    }

    private fun onAuthenticated() {
        authenticated = true
        pendingPingNonce = null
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
            if (!current.send(frame.toByteString())) return@schedule
            DiagLog.d(TAG, "heartbeat sent")
            sendScheduler.schedule({
                if (authenticated && socket === current && pendingPingNonce == nonceB64) {
                    pendingPingNonce = null
                    authenticated = false
                    socket = null
                    DiagLog.w(TAG, "heartbeat timeout: session assumed throttled")
                    current.cancel()
                    failStart(Exception("WSS heartbeat timeout"))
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
        val accepted = socket?.send(frame.toByteString()) ?: false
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
        sendScheduler.schedule({
            if (!isRunning() || socket !== current) {
                mainHandler.post { onError(Exception("WSS session closed before send")) }
            } else if (current.send(frame.toByteString())) {
                DiagLog.i(TAG, "publish queued bytes=${frame.size} jitter=${jitterMs}ms")
                mainHandler.post { onSuccess() }
            } else {
                mainHandler.post { onError(Exception("WSS socket closed")) }
            }
        }, jitterMs, TimeUnit.MILLISECONDS)
    }

    private val listener = object : WebSocketListener() {
        override fun onOpen(webSocket: WebSocket, response: Response) {
            DiagLog.i(TAG, "TLS/WebSocket established")
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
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

        override fun onMessage(webSocket: WebSocket, bytes: okio.ByteString) {
            val plain = try {
                unpadInternetFrame(directByteBuffer(bytes.toByteArray()))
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
                        DiagLog.i(TAG, "message received bytes=${raw.size}")
                        onMessageReceived?.invoke(raw)
                    }
                }
                "subscribed", "unsubscribed" -> DiagLog.d(TAG, "subscription acknowledged")
                "published" -> DiagLog.d(TAG, "publish acknowledged")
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

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            authenticated = false
            pendingPingNonce = null
            webSocket.close(1000, null)
            DiagLog.i(TAG, "server closing code=$code")
        }

        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) {
            authenticated = false
            pendingPingNonce = null
            DiagLog.i(TAG, "closed code=$code")
        }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            val error = Exception("WSS failure: ${t.javaClass.simpleName}")
            if (authenticated) {
                authenticated = false
                pendingPingNonce = null
                DiagLog.w(TAG, "session failed: ${t.javaClass.simpleName}")
            } else {
                failStart(error)
            }
        }
    }

    private fun handleChallenge(webSocket: WebSocket, obj: JSONObject) {
        try {
            val nonce = Base64.decode(obj.getString("nonce"), Base64.DEFAULT)
            val proof = signRelayAuth(keyPair, parsed!!.host, directByteBuffer(nonce))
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
                failStart(Exception("WSS auth send failed"))
            } else {
                DiagLog.i(TAG, "auth sent")
            }
        } catch (e: Exception) {
            DiagLog.e(TAG, "challenge processing failed ${e.javaClass.simpleName}")
            failStart(Exception("WSS challenge processing failed"))
            webSocket.close(1008, "auth failed")
        }
    }

    companion object {
        private const val TAG = "RoyWss"
        private const val HEARTBEAT_TIMEOUT_MS = 15_000L
    }
}
