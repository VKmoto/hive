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
import android.net.wifi.p2p.nsd.WifiP2pDnsSdServiceInfo
import android.net.wifi.p2p.nsd.WifiP2pDnsSdServiceRequest
import android.net.wifi.p2p.WifiP2pManager.ActionListener
import android.net.wifi.p2p.WifiP2pManager.Channel
import android.net.wifi.p2p.WifiP2pManager.ChannelListener
import android.net.wifi.p2p.WifiP2pManager.ConnectionInfoListener
import android.os.Build
import android.os.Handler
import android.os.Looper
import android.os.SystemClock
import com.hive.messenger.diagnostics.DiagLog
import java.io.IOException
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
        DiagLog.w(TAG, "P2P channel disconnected")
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

    /** Идёт попытка P2P connect. */
    private var connecting = false
    private var localP2pAddress: String? = null
    private var nextConnectAttemptAtMs: Long = 0L

    private var localServiceInfo: WifiP2pDnsSdServiceInfo? = null
    private var serviceRequest: WifiP2pDnsSdServiceRequest? = null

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

        // Версия протокола в типе сервиса: несовместимые Roy-v2 не попадут в connect.
        private const val ROY_SERVICE_TYPE = "_roy-v1._tcp"
        // Официальный Android-пример использует instance name с ведущим '_'.
        // На некоторых OEM это влияет на валидацию addLocalService.
        private const val ROY_SERVICE_INSTANCE = "_roy"
        private const val DNS_SD_SERVICE_ACTION = "android.net.wifi.p2p.DNS_SD_SERVICE"

        /** Интервал повторного discovery, если группа не сформирована (мс). */
        private const val DISCOVERY_RETRY_MS = 10_000L

        /** Задержка перед запросом connection info после connect (мс). */
        private const val CONNECTION_INFO_DELAY_MS = 2_000L

        /** Задержка перед повторной попыткой подключения (мс). */
        private const val RECONNECT_DELAY_MS = 3_000L

        private fun p2pFailureName(reasonCode: Int): String = when (reasonCode) {
            WifiP2pManager.ERROR -> "ERROR"
            WifiP2pManager.P2P_UNSUPPORTED -> "P2P_UNSUPPORTED"
            WifiP2pManager.BUSY -> "BUSY"
            WifiP2pManager.NO_SERVICE_REQUESTS -> "NO_SERVICE_REQUESTS"
            else -> "UNKNOWN($reasonCode)"
        }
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
        running = true

        // 1. Сервер: слушаем входящие соединения на SERVER_PORT.
        if (!startServer()) {
            running = false
            onError(Exception("Server socket bind failed on port $SERVER_PORT"))
            return
        }

        // 2. Receiver: отслеживаем состояние P2P (пиры, соединение, группа).
        registerReceiverIfNeeded()
        registerDnsSdListeners()
        wifiP2pManager.requestDeviceInfo(channel) { device ->
            localP2pAddress = device?.deviceAddress
            DiagLog.i(TAG, "Local P2P address learned=${device?.deviceAddress != null}")
        }

        // 3. Рекламируем Roy-сервис и ищем совместимые DNS-SD service requests.
        advertiseRoyServiceAndDiscover()
    }

    private fun registerDnsSdListeners() {
        wifiP2pManager.setDnsSdResponseListeners(
            channel,
            WifiP2pManager.DnsSdServiceResponseListener { _, registrationType, device ->
                if (!running || device == null) return@DnsSdServiceResponseListener
                if (registrationType?.startsWith(ROY_SERVICE_TYPE) == true) {
                    DiagLog.i(TAG, "Found Roy service: ${device.deviceName}")
                    if (!shouldInitiate(device)) {
                        DiagLog.i(TAG, "Waiting as responder; peer owns connection initiation")
                        return@DnsSdServiceResponseListener
                    }
                    connectToPeer(device)
                }
            },
            WifiP2pManager.DnsSdTxtRecordListener { _, txtRecordMap, _ ->
                if (txtRecordMap["v"] != "1") {
                    DiagLog.w(TAG, "Ignoring incompatible Roy service TXT")
                }
            },
        )
    }

    private fun advertiseRoyServiceAndDiscover() {
        if (!running) return
        try {
            val info = WifiP2pDnsSdServiceInfo.newInstance(
                ROY_SERVICE_INSTANCE,
                ROY_SERVICE_TYPE,
                mapOf("v" to "1"),
            )
            localServiceInfo = info
            wifiP2pManager.addLocalService(channel, info, object : ActionListener {
                override fun onSuccess() {
                    DiagLog.i(TAG, "Local Roy service advertised")
                    addServiceRequest()
                }

                override fun onFailure(reasonCode: Int) {
                    DiagLog.w(TAG, "addLocalService failed: ${p2pFailureName(reasonCode)}")
                    addServiceRequest()
                }
            })
        } catch (e: SecurityException) {
            DiagLog.w(TAG, "DNS-SD denied: ${e.message}")
            onStartError?.invoke(e)
        }
    }

    private fun addServiceRequest() {
        if (!running) return
        try {
            val request = WifiP2pDnsSdServiceRequest.newInstance(ROY_SERVICE_TYPE)
            serviceRequest = request
            wifiP2pManager.addServiceRequest(channel, request, object : ActionListener {
                override fun onSuccess() {
                    DiagLog.i(TAG, "Roy DNS-SD service request added")
                    startDiscovery()
                }

                override fun onFailure(reasonCode: Int) {
                    DiagLog.w(TAG, "addServiceRequest failed: ${p2pFailureName(reasonCode)}")
                    serviceRequest = null
                    mainHandler.postDelayed({
                        if (running) startDiscovery()
                    }, DISCOVERY_RETRY_MS)
                }
            })
        } catch (e: SecurityException) {
            DiagLog.w(TAG, "DNS-SD request denied: ${e.message}")
            onStartError?.invoke(e)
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
                        DiagLog.i(TAG, "Incoming connection accepted")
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
        if (serviceRequest == null) {
            // Повторная регистрация service request, если первая не удалась.
            addServiceRequest()
            return
        }
        try {
            wifiP2pManager.discoverServices(channel, object : ActionListener {
                override fun onSuccess() {
                    DiagLog.i(TAG, "Roy DNS-SD discovery started")
                }

                override fun onFailure(reasonCode: Int) {
                    DiagLog.w(TAG, "DNS-SD discovery failed: ${p2pFailureName(reasonCode)}")
                    // Повторяем discovery с задержкой, не считаем фатальным:
                    // Wi-Fi может включиться позже.
                    mainHandler.postDelayed({
                        if (running) startDiscovery()
                    }, DISCOVERY_RETRY_MS)
                }
            })
        } catch (e: SecurityException) {
            DiagLog.w(TAG, "Discovery denied: ${e.message}")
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
        // Убираем DNS-SD рекламу и запрос, чтобы не оставлять сервис после stop.
        try {
            serviceRequest?.let { request ->
                wifiP2pManager.removeServiceRequest(channel, request, null)
            }
            localServiceInfo?.let { info ->
                wifiP2pManager.removeLocalService(channel, info, null)
            }
        } catch (_: Exception) {
            // Канал/сервис уже удалены системой.
        }
        serviceRequest = null
        localServiceInfo = null
        // P2P-группа: снимаем, чтобы не оставлять Wi-Fi Direct активным.
        try {
            wifiP2pManager.removeGroup(channel, null)
        } catch (_: SecurityException) {
            DiagLog.w(TAG, "removeGroup: no permission")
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
                    DiagLog.d(TAG, "P2P peers changed (service discovery decides)")

                DNS_SD_SERVICE_ACTION -> DiagLog.d(TAG, "DNS-SD service event")

                WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION ->
                    wifiP2pManager.requestConnectionInfo(channel, connectionInfoListener)

                WifiP2pManager.WIFI_P2P_THIS_DEVICE_CHANGED_ACTION -> {
                    val device = intent.getParcelableExtra(
                        WifiP2pManager.EXTRA_WIFI_P2P_DEVICE
                    ) as? WifiP2pDevice
                    if (device != null) localP2pAddress = device.deviceAddress
                    DiagLog.i(TAG, "This device changed")
                }

                WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION ->
                    DiagLog.i(TAG, "Wi-Fi P2P state changed")
            }
        }
    }

    private val intentFilter = IntentFilter().apply {
        addAction(WifiP2pManager.WIFI_P2P_STATE_CHANGED_ACTION)
        addAction(WifiP2pManager.WIFI_P2P_PEERS_CHANGED_ACTION)
        addAction(WifiP2pManager.WIFI_P2P_CONNECTION_CHANGED_ACTION)
        addAction(WifiP2pManager.WIFI_P2P_THIS_DEVICE_CHANGED_ACTION)
        addAction(DNS_SD_SERVICE_ACTION)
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

    /** Обе стороны видят P2P-адреса друг друга; connect инициирует только
     *  сторона с большим адресом. Это исключает встречные запросы WPS. */
    private fun shouldInitiate(device: WifiP2pDevice): Boolean {
        val local = localP2pAddress ?: return false
        val remote = device.deviceAddress ?: return false
        return local.compareTo(remote, ignoreCase = true) > 0
    }

    private fun connectToPeer(device: WifiP2pDevice) {
        if (!running || connecting) return
        if (SystemClock.elapsedRealtime() < nextConnectAttemptAtMs) return
        connecting = true
        val config = WifiP2pConfig().apply {
            deviceAddress = device.deviceAddress
            // Детерминированный инициатор становится group owner, отвечающая
            // сторона не вызывает connect одновременно. Это устраняет
            // симметричные встречные WPS-запросы (FAILURE reason=2).
            groupOwnerIntent = 15
        }
        wifiP2pManager.connect(channel, config, object : ActionListener {
            override fun onSuccess() {
                DiagLog.i(TAG, "Connection request sent; waiting for connection info")
                mainHandler.postDelayed({
                    if (running) {
                        wifiP2pManager.requestConnectionInfo(channel, connectionInfoListener)
                    }
                }, CONNECTION_INFO_DELAY_MS)
            }

            override fun onFailure(reasonCode: Int) {
                connecting = false
                nextConnectAttemptAtMs = SystemClock.elapsedRealtime() + RECONNECT_DELAY_MS
                DiagLog.w(TAG, "Connection failed: $reasonCode")
                // Узлы могут появиться позже — повторный DNS-SD discovery.
                mainHandler.postDelayed({
                    if (running) startDiscovery()
                }, RECONNECT_DELAY_MS)
            }
        })
    }

    private val connectionInfoListener = ConnectionInfoListener { info: WifiP2pInfo ->
        if (!running) return@ConnectionInfoListener
        if (info.groupFormed) {
            DiagLog.i(TAG, "Group formed; isGroupOwner=${info.isGroupOwner}")
            if (info.isGroupOwner) {
                // Мы — group owner: сервер уже слушает; ждём, пока клиент
                // подключится к нам входящим соединением.
                DiagLog.i(TAG, "Group owner, accepting inbound connections")
            } else {
                connectToGroupOwner(info.groupOwnerAddress)
            }
        } else {
            // Группа распалась или не сформирована: соединения мертвы.
            connecting = false
            dropAllPeerSockets()
            DiagLog.i(TAG, "Group not formed; retrying discovery")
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
                DiagLog.i(TAG, "Connected to group owner: $address")
            } catch (e: IOException) {
                connecting = false
                try {
                    socket?.close()
                } catch (_: IOException) {
                }
                DiagLog.w(TAG, "Failed to connect to group owner: ${e.message}")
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

    /** Добавляет сокет в пул; при переходе пула из пустого в непустой будит
     *  outbox через onSuccess. После обрыва и нового подключения — снова. */
    private fun addPeerSocket(socket: Socket) {
        val first = synchronized(sendLock) {
            peerSockets.add(socket)
            connected = true
            peerSockets.size == 1
        }
        if (first) {
            mainHandler.post { if (running) onStartSuccess?.invoke() }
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
                val data = try {
                    WifiDirectFraming.readFrame(input) ?: break
                } catch (e: IllegalArgumentException) {
                    DiagLog.w(TAG, "Invalid frame header: ${e.message}; dropping connection")
                    break
                } catch (e: IOException) {
                    DiagLog.w(TAG, "Truncated frame: ${e.message}; dropping connection")
                    break
                }
                onMessageReceived?.invoke(data)
            }
        } catch (_: IOException) {
            // Соединение закрыто — нормальный сценарий при stop().
        } catch (_: OutOfMemoryError) {
            DiagLog.w(TAG, "Frame too large for memory; dropping connection")
        } finally {
            removePeerSocket(socket)
            try {
                socket.close()
            } catch (_: IOException) {
            }
        }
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
        if (data.size > WifiDirectFraming.MAX_PAYLOAD) {
            onError(
                Exception("Payload too large: ${data.size} > ${WifiDirectFraming.MAX_PAYLOAD}")
            )
            return
        }
        // Копия буфера: вызывающий код может переиспользовать массив.
        val frame = WifiDirectFraming.encode(data)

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
                        DiagLog.w(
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
