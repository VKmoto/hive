package com.hive.messenger.transport

import android.annotation.SuppressLint
import android.content.Context
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pDevice
import android.net.wifi.p2p.WifiP2pDeviceList
import android.net.wifi.p2p.WifiP2pInfo
import android.net.wifi.p2p.WifiP2pManager
import android.net.wifi.p2p.WifiP2pManager.ActionListener
import android.net.wifi.p2p.WifiP2pManager.Channel
import android.net.wifi.p2p.WifiP2pManager.ChannelListener
import android.net.wifi.p2p.WifiP2pManager.ConnectionInfoListener
import android.net.wifi.p2p.WifiP2pManager.PeerListListener
import android.os.Handler
import android.os.Looper
import android.util.Log
import java.io.IOException
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket

/**
 * Wi-Fi Direct транспорт roy (спецификация v2.1, раздел 2.1, 4.3).
 *
 * Роль: клиент — подключается к серверу через P2P discovery; сервер —
 * принимает входящие соединения и обменивается данными через TCP sockets.
 *
 * Wi-Fi Direct используется для bulk-медиа (фото, файлы, видео): быстрее
 * BLE, но требует явного discovery/подключения. BLE остаётся для high-
 * приоритета (текст, голос, служебные кадры) — fallback без Wi-Fi Direct.
 *
 * Этот класс — обвязка Android Wi-Fi P2P API; логика кадрирования/сборки
 * вынесена в общий формат wire-протокола roy ([decodeMessage]).
 */
@SuppressLint("MissingPermission")
class WifiDirectTransport(private val context: Context) : Transport {

    override val id: String = "wifi_direct"

    private val wifiP2pManager =
        context.getSystemService(Context.WIFI_P2P_SERVICE) as WifiP2pManager
    
    private val channelListener = ChannelListener {
        // Channel disconnected — транспорт остановлен.
        Log.w(TAG, "P2P channel disconnected")
    }
    
    private val channel: Channel = wifiP2pManager.initialize(context, Looper.getMainLooper(), channelListener)
    private val mainHandler = Handler(Looper.getMainLooper())

    // --- Клиентская часть (подключение + отправка) ---
    private var serverSocket: ServerSocket? = null
    private var clientSocket: Socket? = null
    private var connected = false
    private var connecting = false

    // --- Серверная часть (advertising + приём) ---
    private var acceptThread: Thread? = null

    private var onMessageReceived: ((ByteArray) -> Unit)? = null
    private var onStartSuccess: (() -> Unit)? = null
    private var onStartError: ((Exception) -> Unit)? = null

    /** Порт для серверного приёма входящих. */
    private val serverPort = 8888

    companion object {
        private const val TAG = "RoyWifiDirect"

        /** Таймаут discovery/connection (мс). */
        private const val DISCOVERY_TIMEOUT_MS = 15_000L

        /** Максимальный размер блока в одном TCP-записи (64 КБ). */
        private const val CHUNK_SIZE = 65_536
    }

    private val channelListener = ChannelListener {
        // Channel disconnected — транспорт остановлен.
        Log.w(TAG, "P2P channel disconnected")
    }

    /**
     * Запускает транспорт: discovery → подключение к первому найденному
     * Roy-узлу → приём входящих.
     */
    override fun start(onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        onStartSuccess = onSuccess
        onStartError = onError

        // 1. Discovery: ищем Roy-узлы через P2P peer discovery.
        wifiP2pManager.discoverPeers(channel, object : ActionListener {
            override fun onSuccess() {
                Log.i(TAG, "Peer discovery started")
            }

            override fun onFailure(reasonCode: Int) {
                Log.w(TAG, "Peer discovery failed: $reasonCode")
                onError(Exception("Peer discovery failed"))
            }
        })

        // 2. Сервер: слушаем входящие соединения на serverPort.
        startServer(onError)

        // 3. Клиент: подключаемся к первому найденному узлу через 5 сек.
        mainHandler.postDelayed({
            wifiP2pManager.requestPeers(channel, peerListListener)
        }, 5_000L)
    }

    private val peerListListener = PeerListListener { deviceList: WifiP2pDeviceList ->
        handlePeerList(deviceList)
    }

    private fun handlePeerList(deviceList: WifiP2pDeviceList) {
        val devices = deviceList.deviceList
        if (devices.isNotEmpty()) {
            val firstDevice = devices.first()
            Log.i(TAG, "Found peer: ${firstDevice.deviceName} (${firstDevice.deviceAddress})")
            connectToPeer(firstDevice)
        } else {
            Log.i(TAG, "No peers found")
            // Ожидаем появления пиров — повторим requestPeers.
            mainHandler.postDelayed({
                wifiP2pManager.requestPeers(channel, peerListListener)
            }, DISCOVERY_TIMEOUT_MS)
        }
    }

    private fun connectToPeer(device: WifiP2pDevice) {
        if (connected || connecting) return
        connecting = true
        val config = WifiP2pConfig().apply {
            deviceAddress = device.deviceAddress
            // WPS: P2P_GROUP_OWNER_INTENT=0 → не являемся group owner.
            groupOwnerIntent = 0
        }
        wifiP2pManager.connect(channel, config, object : ActionListener {
            override fun onSuccess() {
                // Подключение запущено — ждём requestConnectionInfo.
                Log.i(TAG, "Connection request sent")
                mainHandler.postDelayed({
                    wifiP2pManager.requestConnectionInfo(channel, connectionInfoListener)
                }, 3_000L)
            }

            override fun onFailure(reasonCode: Int) {
                connecting = false
                Log.w(TAG, "Connection failed: $reasonCode")
                onStartError?.invoke(Exception("P2P connection failed"))
            }
        })
    }

    private val connectionInfoListener = ConnectionInfoListener { info: WifiP2pInfo ->
        if (info.groupFormed && info.isGroupOwner) {
            // Мы — group owner: принимаем входящие.
            Log.i(TAG, "Group owner, waiting for peers...")
            connected = true
            onStartSuccess?.invoke()
        } else if (info.groupFormed) {
            // Мы — client: подключаемся к group owner.
            val ownerAddress = info.groupOwnerAddress
            Log.i(TAG, "Connecting to group owner: $ownerAddress")
            connectToGroupOwner(ownerAddress)
        } else {
            Log.w(TAG, "Group not formed")
            connecting = false
        }
    }

    private fun connectToGroupOwner(address: java.net.InetAddress?) {
        if (address == null) {
            connecting = false
            return
        }
        Thread {
            try {
                clientSocket = Socket()
                // Подключаемся к group owner на порт serverPort.
                clientSocket?.connect(InetSocketAddress(address, serverPort), 5_000)
                connected = true
                connecting = false
                Log.i(TAG, "Connected to group owner")
                onStartSuccess?.invoke()
            } catch (e: IOException) {
                connecting = false
                Log.w(TAG, "Failed to connect to group owner: ${e.message}")
                onStartError?.invoke(e)
            }
        }.start()
    }

    /**
     * Запускает серверный приём: ServerSocket на serverPort, фоновый поток
     * принимает входящие и читает данные.
     */
    private fun startServer(onError: (Exception) -> Unit) {
        try {
            serverSocket = ServerSocket(serverPort)
            acceptThread = Thread {
                try {
                    while (!Thread.currentThread().isInterrupted) {
                        val socket = serverSocket?.accept() ?: break
                        Log.i(TAG, "Incoming connection accepted")
                        handleIncoming(socket)
                    }
                } catch (_: IOException) {
                    // Socket закрыт при остановке транспорта.
                }
            }.apply {
                isDaemon = true
                start()
            }
        } catch (e: IOException) {
            onError(e)
        }
    }

    /**
     * Обрабатывает входящий socket: читает длину блока (4 байта int LE) +
     * данные, передаёт в [onMessageReceived].
     */
    private fun handleIncoming(socket: Socket) {
        Thread {
            try {
                val input = socket.getInputStream()
                while (!Thread.currentThread().isInterrupted) {
                    // Читаем длину блока (4 байта int LE).
                    val lenBytes = ByteArray(4)
                    var read = input.read(lenBytes)
                    if (read != 4) break
                    val len = (lenBytes[0].toInt() and 0xFF) or
                        ((lenBytes[1].toInt() and 0xFF) shl 8) or
                        ((lenBytes[2].toInt() and 0xFF) shl 16) or
                        ((lenBytes[3].toInt() and 0xFF) shl 24)
                    if (len <= 0 || len > CHUNK_SIZE * 16) break

                    // Читаем данные блоками (chunked для больших медиа).
                    val data = ByteArray(len)
                    var offset = 0
                    while (offset < len) {
                        read = input.read(data, offset, len - offset)
                        if (read <= 0) break
                        offset += read
                    }
                    if (offset == len) {
                        onMessageReceived?.invoke(data)
                    }
                }
            } catch (_: IOException) {
                // Соединение закрыто.
            } finally {
                try {
                    socket.close()
                } catch (_: IOException) {
                }
            }
        }.start()
    }

    /**
     * Отправляет данные через Wi-Fi Direct: подключается к серверу (если
     * ещё не подключены) → записывает длину (4 байта int LE) + данные.
     */
    override fun send(data: ByteArray, onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        if (!connected) {
            onError(Exception("Not connected"))
            return
        }
        val socket = clientSocket ?: run {
            onError(Exception("Client socket not available"))
            return
        }
        Thread {
            try {
                val output = socket.getOutputStream()
                // Записываем длину блока (4 байта int LE).
                val len = data.size
                val lenBytes = byteArrayOf(
                    (len and 0xFF).toByte(),
                    ((len shr 8) and 0xFF).toByte(),
                    ((len shr 16) and 0xFF).toByte(),
                    ((len shr 24) and 0xFF).toByte(),
                )
                output.write(lenBytes)
                // Записываем данные.
                var offset = 0
                while (offset < len) {
                    val chunkLen = minOf(CHUNK_SIZE, len - offset)
                    output.write(data, offset, chunkLen)
                    offset += chunkLen
                }
                output.flush()
                onSuccess()
            } catch (e: IOException) {
                onError(e)
            }
        }.start()
    }

    override fun setOnMessageReceived(handler: (ByteArray) -> Unit) {
        onMessageReceived = handler
    }

    override fun isRunning(): Boolean = connected || serverSocket != null

    override fun stop() {
        try {
            acceptThread?.interrupt()
            serverSocket?.close()
            clientSocket?.close()
            wifiP2pManager.removeGroup(channel, null)
        } catch (e: IOException) {
            Log.w(TAG, "Stop failed: ${e.message}")
        } finally {
            acceptThread = null
            serverSocket = null
            clientSocket = null
            connected = false
            connecting = false
        }
    }
}