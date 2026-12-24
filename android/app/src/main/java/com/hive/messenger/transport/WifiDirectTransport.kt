package com.hive.messenger.transport

import android.annotation.SuppressLint
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.net.wifi.p2p.WifiP2pConfig
import android.net.wifi.p2p.WifiP2pDevice
import android.net.wifi.p2p.WifiP2pInfo
import android.net.wifi.p2p.WifiP2pManager
import android.net.wifi.p2p.WifiP2pManager.ActionListener
import android.net.wifi.p2p.WifiP2pManager.Channel
import android.net.wifi.p2p.WifiP2pManager.ChannelListener
import android.net.wifi.p2p.WifiP2pManager.ConnectionInfoListener
import android.net.wifi.p2p.WifiP2pManager.PeerListListener
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.util.Log
import java.io.IOException
import java.io.InputStream
import java.net.InetSocketAddress
import java.net.ServerSocket
import java.net.Socket

/**
 * Wi-Fi Direct транспорт roy (спецификация v2.1, раздел 2.1, 4.3).
 *
 * Роль: симультанная — каждый узел одновременно и сервер (слушает входящие
 * TCP-соединения на [SERVER_PORT]), и клиент (подключается к group owner
 * после P2P discovery). В группе Wi-Fi Direct все узлы видят group owner;
 * входящие (accept) и исходящие (client connect) сокеты хранятся в одном
 * пуле [peerSockets], поэтому [send] пишет кадр во все живые соединения —
 * это покрывает и групповой broadcast через любого подключённого пира.
 *
 * Wi-Fi Direct используется для bulk-медиа (фото, файлы, видео): быстрее
 * BLE, но требует discovery/подключения. BLE остаётся для high-приоритета
 * (текст, голос, служебные кадры) — fallback без Wi-Fi Direct.
 *
 * Формат кадра: 4 байта длины (int LE, беззнаковая) + payload. TCP —
 * потоковая среда с фрагментацией и склейкой; чтение идёт побайтовым
 * [readFully], поэтому границы кадров восстанавливаются корректно.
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
        // Channel disconnected — транспорт больше не работает; останавливаемся.
        Log.w(TAG, "P2P channel disconnected")
        stop()
    }

    private val channel: Channel =
        wifiP2pManager.initialize(context, Looper.getMainLooper(), channelListener)

    private val mainHandler = Handler(Looper.getMainLooper())

    // --- Состояние ---

    /** Транспорт запущен (start вызван, stop не вызывался). */
    private var running = false

    /** Есть хотя бы одно живое peer-соединение (входящее или исходящее). */
    private var connected = false

    /** onSuccess из start() уже вызван (не более одного раза за сессию). */
    private var startSuccessFired = false

    /** setDeviceName("Roy") применён: подключаемся только к Roy-узлам. */
    private var acceptOnlyRoyPeers = false

    /** Идёт попытка P2P connect. */
    private var connecting = false

    // --- Серверная часть ---
    private var serverSocket: ServerSocket? = null
    private var acceptThread: Thread? = null

    // --- Пул peer-сокетов (исходящие к group owner + входящие accept) ---
    private val peerSockets = mutableListOf<Socket>()

    /** Сериализация записи в сокет-пул: один writer за раз. */
    private val sendLock = Any()

    // --- Колбэки ---
    private var onMessageReceived: ((ByteArray) -> Unit)? = null
    private var onStartSuccess: (() -> Unit)? = null
    private var onStartError: ((Exception) -> Unit)? = null

    companion object {
        private const val TAG = "RoyWifiDirect"

        /** Порт серверного приёма входящих. */
        private const val SERVER_PORT = 8888

        /** Имя P2P-узла Roy для отбора совместимых соседей. */
        private const val ROY_P2P_NAME = "Roy"

        /** Максимальный размер payload одного кадра: видео spec §4.3 —
         *  до 50 МБ, берём запас до 64 МБ. */
        private const val MAX_PAYLOAD = 64 * 1024 * 1024

        /** Интервал повторного discovery, если группа не сформирована (мс). */
        private const val DISCOVERY_RETRY_MS = 10_000L

        /** Интервал опроса списка пиров (мс). */
        private const val PEER_POLL_MS = 5_000L

        /** Задержка перед запросом connection info после connect (мс). */
        private const val CONNECTION_INFO_DELAY_MS = 2_000L

        /** Задержка перед повторной попыткой подключения (мс). */
        private const val RECONNECT_DELAY_MS = 3_000L
    }

    // ------------------------------------------------------------------
    // Lifecycle: start / stop / isRunning
    // ------------------------------------------------------------------

    /**
     * Запускает транспорт: серверный приём + P2P discovery + клиентское
     * подключение к обнаруженным пирам. Идемпотентен: повторный вызов при
     * уже запущенном транспорте игнорируется.
     */
    override fun start(onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        if (running) return
        onStartSuccess = onSuccess
        onStartError = onError
        startSuccessFired = false
        running = true

        // 1. Сервер: слушаем входящие соединения на SERVER_PORT.
        if (!startServer()) {
            running = false
            onError(Exception("Server socket bind failed on port $SERVER_PORT"))
            return
        }

        // 2. Receiver: отслеживаем состояние P2P (пиры, соединение, группа).
        registerReceiverIfNeeded()

        // 3. Помечаем узел как Roy и запускаем discovery совместимых пиров.
        advertiseNameThenDiscover()
    }

    /** setDeviceName задаёт видимое P2P-имя; после него discovery отличает
     *  Roy-узлы от посторонних Wi-Fi Direct устройств. */
    private fun advertiseNameThenDiscover() {
        try {
            wifiP2pManager.setDeviceName(channel, ROY_P2P_NAME, object : ActionListener {
                override fun onSuccess() {
                    acceptOnlyRoyPeers = true
                    startDiscovery()
                }

                override fun onFailure(reasonCode: Int) {
                    Log.w(TAG, "setDeviceName failed: $reasonCode; peer filter off")
                    acceptOnlyRoyPeers = false
                    startDiscovery()
                }
            })
        } catch (e: SecurityException) {
            Log.w(TAG, "setDeviceName denied: ${e.message}; peer filter off")
            acceptOnlyRoyPeers = false
            startDiscovery()
        }
    }

    private fun startServer(): Boolean {
        return try {
            val socket = ServerSocket(SERVER_PORT)
            socket.reuseAddress = true
            serverSocket = socket
            acceptThread = Thread {
                try {
                    while (!Thread.currentThread().isInterrupted) {
                        val socket = serverSocket?.accept() ?: break
                        Log.i(TAG, "Incoming connection accepted")
                        addPeerSocket(socket)
                        Thread { handleIncoming(socket) }.apply {
                            isDaemon = true
                            start()
                        }
                    }
                } catch (_: IOException) {
                    // Socket закрыт при остановке транспорта.
                }
            }.apply {
                isDaemon = true
                start()
            }
            true
        } catch (_: IOException) {
            false
        }
    }

    private fun startDiscovery() {
        try {
            wifiP2pManager.discoverPeers(channel, object : ActionListener {
                override fun onSuccess() {
                    Log.i(TAG, "Peer discovery started")
                    // Discovery асинхронен; на части прошивок PEERS_CHANGED
                    // может не прийти — периодически переспрашиваем список.
                    mainHandler.postDelayed({
                        if (running) wifiP2pManager.requestPeers(channel, peerListListener)
                    }, PEER_POLL_MS)
                }

                override fun onFailure(reasonCode: Int) {
                    Log.w(TAG, "Peer discovery failed: $reasonCode")
                    // Повторяем discovery с задержкой, не считаем фатальным:
                    // Wi-Fi может включиться позже.
                    mainHandler.postDelayed({
                        if (running) startDiscovery()
                    }, DISCOVERY_RETRY_MS)
                }
            })
        } catch (e: SecurityException) {
            Log.w(TAG, "Discovery denied: ${e.message}")
            onStartError?.invoke(e)
        }
    }

    /**
     * Останавливает транспорт: закрывает сокеты и потоки, снимает receiver,
     * убирает P2P-группу. Идемпотентен; колбэки не вызываются.
     */
    override fun stop() {
        running = false
        try {
            context.unregisterReceiver(p2pReceiver)
        } catch (_: Exception) {
            // Не зарегистрирован или уже снят.
        }
        // Сокеты: закрытие разблокирует accept() и read()/write().
        val sockets = synchronized(sendLock) {
            val copy = peerSockets.toList()
            peerSockets.clear()
            copy
        }
        for (socket in sockets) {
            try {
                socket.close()
            } catch (_: IOException) {
            }
        }
        try {
            serverSocket?.close()
        } catch (_: IOException) {
        }
        acceptThread?.interrupt()
        acceptThread = null
        serverSocket = null
        connected = false
        connecting = false
        // P2P-группа: снимаем, чтобы не оставлять Wi-Fi Direct активным.
        try {
            wifiP2pManager.removeGroup(channel, null)
        } catch (_: SecurityException) {
            Log.w(TAG, "removeGroup: no permission")
        }
    }

    override fun isRunning(): Boolean = running && connected

    // ------------------------------------------------------------------
    // Broadcast receiver: PEERS_CHANGED / CONNECTION_CHANGED / THIS_DEVICE
    // ------------------------------------------------------------------

    private val p2pReceiver = object : BroadcastReceiver() {
        override fun onReceive(ctx: Context, intent: Intent) {
            if (!running) return
            when (intent.action) {
                WifiP2pManager.WIFI_P2P_PEERS_CHANGED_ACTION ->
                    wifiP2pManager.requestPeers(channel, peerListListener)

                WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION ->
                    wifiP2pManager.requestConnectionInfo(channel, connectionInfoListener)

                WifiP2pManager.WIFI_P2P_THIS_DEVICE_CHANGED_ACTION ->
                    Log.i(TAG, "This device changed")

                WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION ->
                    Log.i(TAG, "Wi-Fi P2P state changed")
            }
        }
    }

    private val intentFilter = IntentFilter().apply {
        addAction(WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION)
        addAction(WifiP2pManager.WIFI_P2P_PEERS_CHANGED_ACTION)
        addAction(WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION)
        addAction(WifiP2pManager.WIFI_P2P_THIS_DEVICE_CHANGED_ACTION)
    }

    /** Регистрация receiver с учётом dynamic-флагов Android 13+ (API 33). */
    private fun registerReceiverIfNeeded() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            context.registerReceiver(
                p2pReceiver, intentFilter, Context.RECEIVER_NOT_EXPORTED,
            )
        } else {
            @Suppress("DEPRECATION")
            context.registerReceiver(p2pReceiver, intentFilter)
        }
    }

    // ------------------------------------------------------------------
    // Discovery → подключение
    // ------------------------------------------------------------------

    private val peerListListener: PeerListListener = PeerListListener { deviceList ->
        if (!running) return@PeerListListener
        val devices = deviceList.deviceList.filter {
            !acceptOnlyRoyPeers || it.deviceName == ROY_P2P_NAME
        }
        // Подключаемся к первому пиру, который ещё не подключён/не приглашён.
        val candidate = devices.firstOrNull {
            it.status != WifiP2pDevice.CONNECTED &&
                it.status != WifiP2pDevice.INVITED &&
                it.status != WifiP2pDevice.FAILED
        }
        if (candidate != null) {
            Log.i(TAG, "Found peer: ${candidate.deviceName} (${candidate.deviceAddress})")
            connectToPeer(candidate)
        } else if (devices.isEmpty()) {
            Log.i(TAG, "No peers found; retry poll")
            mainHandler.postDelayed({
                if (running) wifiP2pManager.requestPeers(channel, peerListListener)
            }, PEER_POLL_MS)
        }
    }

    private fun connectToPeer(device: WifiP2pDevice) {
        if (!running || connecting) return
        connecting = true
        val config = WifiP2pConfig().apply {
            deviceAddress = device.deviceAddress
            // Не являемся group owner: group owner должен один, intent=0
            // склоняет нас к роли клиента.
            groupOwnerIntent = 0
        }
        wifiP2pManager.connect(channel, config, object : ActionListener {
            override fun onSuccess() {
                Log.i(TAG, "Connection request sent; waiting for connection info")
                mainHandler.postDelayed({
                    if (running) {
                        wifiP2pManager.requestConnectionInfo(channel, connectionInfoListener)
                    }
                }, CONNECTION_INFO_DELAY_MS)
            }

            override fun onFailure(reasonCode: Int) {
                connecting = false
                Log.w(TAG, "Connection failed: $reasonCode")
                // Пиры могут появиться позже — повторный опрос.
                mainHandler.postDelayed({
                    if (running) wifiP2pManager.requestPeers(channel, peerListListener)
                }, RECONNECT_DELAY_MS)
            }
        })
    }

    private val connectionInfoListener = ConnectionInfoListener { info: WifiP2pInfo ->
        if (!running) return@ConnectionInfoListener
        if (info.groupFormed) {
            Log.i(TAG, "Group formed; isGroupOwner=${info.isGroupOwner}")
            if (info.isGroupOwner) {
                // Мы — group owner: сервер уже слушает; ждём, пока клиент
                // подключится к нам входящим соединением.
                Log.i(TAG, "Group owner, accepting inbound connections")
            } else {
                connectToGroupOwner(info.groupOwnerAddress)
            }
        } else {
            // Группа распалась или не сформирована: соединения мертвы.
            connecting = false
            dropAllPeerSockets()
            Log.i(TAG, "Group not formed; retrying discovery")
            mainHandler.postDelayed({
                if (running) startDiscovery()
            }, DISCOVERY_RETRY_MS)
        }
    }

    private fun connectToGroupOwner(address: java.net.InetAddress?) {
        if (address == null || !running) {
            connecting = false
            return
        }
        // Уже подключены к этому владельцу — не дублируем соединение.
        synchronized(sendLock) {
            if (peerSockets.any { it.isConnected && it.inetAddress == address }) {
                connecting = false
                return
            }
        }
        Thread {
            var socket: Socket? = null
            try {
                socket = Socket()
                socket.connect(InetSocketAddress(address, SERVER_PORT), 5_000)
                socket.tcpNoDelay = true
                addPeerSocket(socket)
                connecting = false
                Log.i(TAG, "Connected to group owner: $address")
            } catch (e: IOException) {
                connecting = false
                try {
                    socket?.close()
                } catch (_: IOException) {
                }
                Log.w(TAG, "Failed to connect to group owner: ${e.message}")
                // Владелец мог сменить группу — переспросим connection info.
                mainHandler.postDelayed({
                    if (running) {
                        wifiP2pManager.requestConnectionInfo(channel, connectionInfoListener)
                    }
                }, RECONNECT_DELAY_MS)
            }
        }.apply {
            isDaemon = true
            start()
        }
    }

    // ------------------------------------------------------------------
    // Пул peer-сокетов
    // ------------------------------------------------------------------

    /** Добавляет сокет в пул; помечает транспорт подключённым и один раз
     *  вызывает start-once onSuccess при первом живом соединении. */
    private fun addPeerSocket(socket: Socket) {
        val first = synchronized(sendLock) {
            peerSockets.add(socket)
            connected = true
            peerSockets.size == 1
        }
        if (first && !startSuccessFired) {
            startSuccessFired = true
            mainHandler.post { onStartSuccess?.invoke() }
        }
    }

    /** Удаляет сокет из пула; если пул пуст — транспорт не подключён. */
    private fun removePeerSocket(socket: Socket) {
        val empty = synchronized(sendLock) {
            peerSockets.remove(socket)
            peerSockets.isEmpty()
        }
        if (empty) connected = false
    }

    /** Закрывает и очищает все peer-сокеты (группа распалась / stop). */
    private fun dropAllPeerSockets() {
        val sockets = synchronized(sendLock) {
            val copy = peerSockets.toList()
            peerSockets.clear()
            copy
        }
        for (socket in sockets) {
            try {
                socket.close()
            } catch (_: IOException) {
            }
        }
        connected = false
    }

    /** Снимок живых сокетов для отправки. */
    private fun snapshotSockets(): List<Socket> = synchronized(sendLock) {
        peerSockets.filter { it.isConnected && !it.isClosed }
    }

    // ------------------------------------------------------------------
    // Приём: length-prefixed кадры из TCP-потока
    // ------------------------------------------------------------------

    /**
     * Обрабатывает входящий socket: читает кадры (4 байта длины LE + данные)
     * побайтовым чтением, чтобы восстановить границы при любой фрагментации
     * и склейке TCP-потока, и передаёт данные в [onMessageReceived].
     */
    private fun handleIncoming(socket: Socket) {
        try {
            val input = socket.getInputStream()
            while (running && !Thread.currentThread().isInterrupted) {
                val len = readLength(input) ?: break
                if (len <= 0 || len > MAX_PAYLOAD) {
                    Log.w(TAG, "Invalid frame length: $len; dropping connection")
                    break
                }
                val data = ByteArray(len)
                if (!readFully(input, data)) {
                    Log.w(TAG, "Truncated frame; dropping connection")
                    break
                }
                onMessageReceived?.invoke(data)
            }
        } catch (_: IOException) {
            // Соединение закрыто — нормальный сценарий при stop().
        } catch (_: OutOfMemoryError) {
            Log.w(TAG, "Frame too large for memory; dropping connection")
        } finally {
            removePeerSocket(socket)
            try {
                socket.close()
            } catch (_: IOException) {
            }
        }
    }

    /** Читает 4-байтовую длину кадра (int LE, беззнаковая) или null при EOF. */
    private fun readLength(input: InputStream): Int? {
        val lenBytes = ByteArray(4)
        if (!readFully(input, lenBytes)) return null
        return (lenBytes[0].toInt() and 0xFF) or
            ((lenBytes[1].toInt() and 0xFF) shl 8) or
            ((lenBytes[2].toInt() and 0xFF) shl 16) or
            ((lenBytes[3].toInt() and 0xFF) shl 24)
    }

    /** Читает ровно [buffer.size] байт или возвращает false при EOF. */
    private fun readFully(input: InputStream, buffer: ByteArray): Boolean {
        var offset = 0
        while (offset < buffer.size) {
            val read = input.read(buffer, offset, buffer.size - offset)
            if (read <= 0) return false
            offset += read
        }
        return true
    }

    // ------------------------------------------------------------------
    // Отправка
    // ------------------------------------------------------------------

    /**
     * Отправляет данные через Wi-Fi Direct: пишет кадр (4 байта длины LE +
     * данные) во все живые peer-сокеты — и исходящие к group owner, и
     * входящие от клиентов (групповой broadcast). [onSuccess] вызывается
     * после полной записи хотя бы в один сокет; [onError] — если запись не
     * удалась ни в один. Все IO — в фоновом потоке, не на main thread.
     */
    override fun send(data: ByteArray, onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        if (!running) {
            onError(Exception("Transport not running"))
            return
        }
        if (data.isEmpty()) {
            onError(Exception("Empty payload"))
            return
        }
        if (data.size > MAX_PAYLOAD) {
            onError(Exception("Payload too large: ${data.size} > $MAX_PAYLOAD"))
            return
        }
        // Копия буфера: вызывающий код может переиспользовать массив.
        val frame = ByteArray(4 + data.size)
        frame[0] = (data.size and 0xFF).toByte()
        frame[1] = ((data.size shr 8) and 0xFF).toByte()
        frame[2] = ((data.size shr 16) and 0xFF).toByte()
        frame[3] = ((data.size shr 24) and 0xFF).toByte()
        System.arraycopy(data, 0, frame, 4, data.size)

        Thread {
            val sockets = snapshotSockets()
            if (sockets.isEmpty()) {
                onError(Exception("Not connected"))
                return@Thread
            }
            // Один writer на весь транспорт: сериализуем запись, чтобы
            // конкурентные send не перемешали кадры в одном сокете.
            var wroteAny = false
            var lastError: Exception? = null
            synchronized(sendLock) {
                for (socket in sockets) {
                    try {
                        val output = socket.getOutputStream()
                        output.write(frame)
                        output.flush()
                        wroteAny = true
                    } catch (e: IOException) {
                        lastError = e
                        Log.w(
                            TAG,
                            "Send failed on ${socket.remoteSocketAddress}: ${e.message}",
                        )
                        // Сокет мёртв: убираем из пула, остальные пробуют.
                        removePeerSocket(socket)
                        try {
                            socket.close()
                        } catch (_: IOException) {
                        }
                    }
                }
            }
            if (wroteAny) {
                onSuccess()
            } else {
                onError(lastError ?: Exception("Not connected"))
            }
        }.apply {
            isDaemon = true
            start()
        }
    }

    override fun setOnMessageReceived(handler: (ByteArray) -> Unit) {
        onMessageReceived = handler
    }
}
