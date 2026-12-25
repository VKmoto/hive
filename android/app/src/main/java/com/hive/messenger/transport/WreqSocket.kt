package com.hive.messenger.transport

import java.nio.charset.StandardCharsets

/**
 * WebSocket поверх потокового JNI-движка wreq/BoringSSL (Chrome149).
 *
 * Один фоновый поток ждёт события native и передаёт их listener'у. Команды
 * send/close неблокирующие; весь протокол Roy (auth/ping/subscribe/publish)
 * и reconnect-политика остаются в [WssTransport].
 */
internal class WreqSocket(
    url: String,
    private val listener: Listener,
) {
    interface Listener {
        fun onOpen(socket: WreqSocket)
        fun onMessage(socket: WreqSocket, text: String)
        fun onMessage(socket: WreqSocket, bytes: ByteArray)
        fun onClosing(socket: WreqSocket, code: Int, reason: String)
        fun onClosed(socket: WreqSocket, code: Int, reason: String)
        fun onFailure(socket: WreqSocket, error: Throwable)
    }

    private val handle: Long = WreqNative.openSocket(url)

    @Volatile
    private var closed = false

    private val pollThread = Thread({ pollLoop() }, "RoyWreqPoll").apply {
        isDaemon = true
    }

    fun start() {
        if (handle == 0L) {
            closed = true
            listener.onFailure(this, Exception("wreq native socket unavailable"))
        } else {
            pollThread.start()
        }
    }

    fun send(bytes: ByteArray): Boolean =
        !closed && handle != 0L && WreqNative.sendBinary(handle, bytes)

    fun send(text: String): Boolean =
        !closed && handle != 0L && WreqNative.sendText(handle, text)

    fun close(code: Int = 1000, reason: String? = null): Boolean {
        if (closed) return false
        closed = true
        WreqNative.closeSocket(handle)
        return true
    }

    fun cancel() {
        close(1000, "cancel")
    }

    private fun pollLoop() {
        try {
            while (!closed) {
                val event = WreqNative.poll(handle, 250) ?: continue
                if (event.isEmpty()) continue
                when (event[0].toInt()) {
                    0 -> break
                    1 -> if (!closed) listener.onOpen(this)
                    2 -> if (!closed) {
                        listener.onMessage(this, String(event, 1, event.size - 1, StandardCharsets.UTF_8))
                    }
                    3 -> if (!closed) listener.onMessage(this, event.copyOfRange(1, event.size))
                    4 -> {
                        val code = if (event.size >= 3) {
                            (event[1].toInt() and 0xff) or ((event[2].toInt() and 0xff) shl 8)
                        } else {
                            1000
                        }
                        val reason = String(event, 3, event.size - 3, StandardCharsets.UTF_8)
                        if (!closed) {
                            closed = true
                            listener.onClosed(this, code, reason)
                        }
                        break
                    }
                    5 -> {
                        val message = String(event, 1, event.size - 1, StandardCharsets.UTF_8)
                        if (!closed) {
                            closed = true
                            listener.onFailure(this, Exception(message))
                        }
                        break
                    }
                }
            }
        } catch (error: Throwable) {
            if (!closed) {
                closed = true
                listener.onFailure(this, Exception("wreq poll failed: ${error.javaClass.simpleName}"))
            }
        } finally {
            closed = true
            WreqNative.closeSocket(handle)
        }
    }
}
