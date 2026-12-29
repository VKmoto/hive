package com.hive.messenger.transport

import android.annotation.SuppressLint
import android.bluetooth.BluetoothAdapter
import android.bluetooth.BluetoothDevice
import android.bluetooth.BluetoothGatt
import android.bluetooth.BluetoothGattCallback
import android.bluetooth.BluetoothGattCharacteristic
import android.bluetooth.BluetoothGattDescriptor
import android.bluetooth.BluetoothGattServer
import android.bluetooth.BluetoothGattServerCallback
import android.bluetooth.BluetoothGattService
import android.bluetooth.BluetoothManager
import android.bluetooth.BluetoothProfile
import android.bluetooth.BluetoothStatusCodes
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.bluetooth.le.BluetoothLeAdvertiser
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.os.Build
import android.os.Handler
import android.os.Looper
import com.hive.messenger.diagnostics.DiagLog
import java.util.ArrayDeque

/**
 * BLE-транспорт roy (спецификация v2.1, раздел 2.1).
 *
 * Роль: simultaneous — узел рекламирует сервис (принимает GATT-подключения)
 * и одновременно сканирует/подключается к другим Roy-узлам. GATT-операция
 * асинхронна: следующую запись отправляем только после onCharacteristicWrite
 * (client) или onNotificationSent (server).
 *
 * Каждый peer имеет собственный BleFraming входящего потока: кадры разных
 * централов не смешиваются.
 */
class BleTransport(private val context: Context) : Transport {

    override val id: String = "ble"

    private val bluetoothManager =
        context.getSystemService(Context.BLUETOOTH_SERVICE) as BluetoothManager
    private val adapter: BluetoothAdapter? = bluetoothManager.adapter

    // --- GATT server (advertising + приём централов) ---
    private var gattServer: BluetoothGattServer? = null
    private var serverTxCharacteristic: BluetoothGattCharacteristic? = null
    private var advertiseCallback: AdvertiseCallback? = null
    private var leAdvertiser: BluetoothLeAdvertiser? = null
    private val subscribedCentrals = HashMap<String, BluetoothDevice>()
    private val serverFraming = HashMap<String, BleFraming>()

    // --- GATT client (сканирование + подключение к другому Roy-узлу) ---
    private var gatt: BluetoothGatt? = null
    private var clientRxCharacteristic: BluetoothGattCharacteristic? = null
    private var connected = false
    private var clientReady = false
    private var connecting = false
    private val clientInboundFraming = BleFraming()

    private var onMessageReceived: ((ByteArray) -> Unit)? = null
    private var onStartSuccess: (() -> Unit)? = null
    private var onStartError: ((Exception) -> Unit)? = null

    @Volatile
    private var running = false
    private val mainHandler = Handler(Looper.getMainLooper())
    private val lock = Any()

    /** Последний MTU, согласованный с удалённым узлом. */
    @Volatile
    private var negotiatedMtu = DEFAULT_MTU

    // Последовательная очередь исходящих передач. Один GATT-обмен за раз.
    private val writeQueue = ArrayDeque<PendingWrite>()
    private val outboundFraming = BleFraming()
    private var activeWrite: PendingWrite? = null

    private data class PendingWrite(
        val frames: List<ByteArray>,
        val toServerCentral: BluetoothDevice?,
        val onSuccess: () -> Unit,
        val onError: (Exception) -> Unit,
        var index: Int = 0,
    )

    companion object {
        private const val TAG = "RoyBle"
        private const val DEFAULT_MTU = 23
        /** Одно окно сканирования; затем пауза, чтобы не жечь батарею. */
        private const val SCAN_TIMEOUT_MS = 10_000L
        private const val SCAN_PAUSE_MS = 5_000L
        private val CCCD_UUID: java.util.UUID =
            java.util.UUID.fromString("00002902-0000-1000-8000-00805f9b34fb")
    }

    private val scanRestartRunnable = Runnable {
        if (running && !connected && !connecting) adapter?.let { startClientScan(it) }
    }

    private val scanTimeoutRunnable: Runnable = object : Runnable {
        override fun run() {
            if (!running || connected) return
            if (connecting) {
                // Ждём завершения connectGatt; проверяем состояние раз в секунду.
                mainHandler.postDelayed(this, 1_000L)
            } else {
                stopClientScan(adapter)
                mainHandler.postDelayed(scanRestartRunnable, SCAN_PAUSE_MS)
            }
        }
    }

    override fun start(onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        synchronized(lock) {
            if (running) return
            running = true
        }
        onStartSuccess = onSuccess
        onStartError = onError
        val bluetoothAdapter = adapter
        if (bluetoothAdapter == null) {
            failStart(Exception("Bluetooth adapter not available"))
            return
        }
        if (!bluetoothAdapter.isEnabled) {
            failStart(Exception("Bluetooth is not enabled"))
            return
        }
        if (!startServer(bluetoothAdapter)) {
            failStart(Exception("BLE GATT server/advertising unavailable"))
            return
        }
        startClientScan(bluetoothAdapter)
    }

    private fun failStart(error: Exception) {
        synchronized(lock) { running = false }
        DiagLog.w(TAG, "BLE start failed: ${error.javaClass.simpleName}: ${error.message}")
        mainHandler.post { onStartError?.invoke(error) }
    }

    /** Сообщает ChatState, что появился реальный канал для передачи. */
    private fun signalReady() {
        if (!running) return
        val callback = onStartSuccess ?: return
        mainHandler.post { if (running) callback() }
    }

    private fun failStartAsync(error: Exception) {
        if (!running) return
        DiagLog.w(TAG, "BLE startup failure: ${error.message}")
        mainHandler.post { if (running) onStartError?.invoke(error) }
    }

    @SuppressLint("MissingPermission")
    private fun startServer(bluetoothAdapter: BluetoothAdapter): Boolean {
        return try {
            val server = bluetoothManager.openGattServer(context, serverCallback) ?: return false
            val service = BluetoothGattService(
                RoyBleProfile.SERVICE_UUID,
                BluetoothGattService.SERVICE_TYPE_PRIMARY,
            )
            val rx = BluetoothGattCharacteristic(
                RoyBleProfile.RX_CHARACTERISTIC_UUID,
                BluetoothGattCharacteristic.PROPERTY_WRITE,
                BluetoothGattCharacteristic.PERMISSION_WRITE,
            )
            val tx = BluetoothGattCharacteristic(
                RoyBleProfile.TX_CHARACTERISTIC_UUID,
                BluetoothGattCharacteristic.PROPERTY_NOTIFY,
                BluetoothGattCharacteristic.PERMISSION_READ,
            )
            val cccd = BluetoothGattDescriptor(
                CCCD_UUID,
                BluetoothGattDescriptor.PERMISSION_READ or BluetoothGattDescriptor.PERMISSION_WRITE,
            )
            tx.addDescriptor(cccd)
            service.addCharacteristic(rx)
            service.addCharacteristic(tx)
            if (!server.addService(service)) {
                server.close()
                return false
            }
            gattServer = server
            serverTxCharacteristic = tx

            val settings = AdvertiseSettings.Builder()
                .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_BALANCED)
                .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_HIGH)
                .setTimeout(0)
                .build()
            val data = AdvertiseData.Builder()
                // Legacy BLE advertisement ≤31 байт: имя устройства + UUID
                // давали ADVERTISE_FAILED_DATA_TOO_BIG (код 1).
                .setIncludeDeviceName(false)
                .addServiceUuid(android.os.ParcelUuid(RoyBleProfile.SERVICE_UUID))
                .build()
            val advertiser = bluetoothAdapter.bluetoothLeAdvertiser ?: run {
                server.close()
                gattServer = null
                serverTxCharacteristic = null
                return false
            }
            leAdvertiser = advertiser
            val callback = object : AdvertiseCallback() {
                override fun onStartSuccess(settingsInEffect: AdvertiseSettings) {
                    DiagLog.i(TAG, "Advertising started")
                }

                override fun onStartFailure(errorCode: Int) {
                    DiagLog.w(TAG, "Advertising failed: $errorCode")
                    failStartAsync(Exception("BLE advertising failed: $errorCode"))
                }
            }
            advertiseCallback = callback
            advertiser.startAdvertising(settings, data, callback)
            true
        } catch (e: SecurityException) {
            failStart(e)
            false
        } catch (e: Exception) {
            failStart(e)
            false
        }
    }

    @SuppressLint("MissingPermission")
    private fun startClientScan(bluetoothAdapter: BluetoothAdapter) {
        if (!running) return
        try {
            if (connected || connecting) return
            val scanner = bluetoothAdapter.bluetoothLeScanner ?: return
            val settings = ScanSettings.Builder()
                .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
                .build()
            scanner.startScan(null, settings, scanCallback)
            mainHandler.removeCallbacks(scanTimeoutRunnable)
            mainHandler.postDelayed(scanTimeoutRunnable, SCAN_TIMEOUT_MS)
        } catch (e: SecurityException) {
            failStartAsync(e)
        } catch (_: Exception) {
            // Bluetooth выключен/недоступен: ждём следующего запуска.
        }
    }

    @SuppressLint("MissingPermission")
    private fun stopClientScan(bluetoothAdapter: BluetoothAdapter?) {
        try {
            bluetoothAdapter?.bluetoothLeScanner?.stopScan(scanCallback)
        } catch (_: Exception) {
            // Scanner уже остановлен/недоступен.
        }
    }

    private val scanCallback = object : ScanCallback() {
        @SuppressLint("MissingPermission")
        override fun onScanResult(callbackType: Int, result: ScanResult) {
            if (!running) return
            val device = result.device
            val record = result.scanRecord ?: return
            val serviceUuids = record.serviceUuids ?: return
            if (serviceUuids.any { it.uuid == RoyBleProfile.SERVICE_UUID }) {
                val shouldConnect = synchronized(lock) {
                    if (connecting || connected) false else {
                        connecting = true
                        true
                    }
                }
                if (!shouldConnect) return
                mainHandler.removeCallbacks(scanTimeoutRunnable)
                mainHandler.removeCallbacks(scanRestartRunnable)
                stopClientScan(adapter)
                connectToDevice(device)
            }
        }
    }

    @SuppressLint("MissingPermission")
    private fun connectToDevice(device: BluetoothDevice) {
        try {
            val newGatt = device.connectGatt(context, false, gattCallback)
            synchronized(lock) {
                if (!running) {
                    connecting = false
                    newGatt?.close()
                    return
                }
                gatt = newGatt
                if (newGatt == null) connecting = false
            }
        } catch (e: SecurityException) {
            synchronized(lock) { connecting = false }
            failStartAsync(e)
        }
    }

    private val gattCallback = object : BluetoothGattCallback() {
        override fun onConnectionStateChange(g: BluetoothGatt, status: Int, newState: Int) {
            if (newState == BluetoothProfile.STATE_CONNECTED && status == BluetoothGatt.GATT_SUCCESS) {
                synchronized(lock) {
                    connecting = false
                    connected = true
                    clientReady = false
                    gatt = g
                }
                DiagLog.i(TAG, "GATT client connected (${g.device.address})")
                g.discoverServices()
                g.requestMtu(517)
            } else if (newState == BluetoothProfile.STATE_DISCONNECTED ||
                status != BluetoothGatt.GATT_SUCCESS
            ) {
                synchronized(lock) {
                    connecting = false
                    connected = false
                    clientReady = false
                    clientRxCharacteristic = null
                    if (gatt === g) gatt = null
                    clientInboundFraming.reset()
                }
                try {
                    g.close()
                } catch (_: Exception) {
                }
                if (running) {
                    mainHandler.postDelayed({ adapter?.let { startClientScan(it) } }, 1_000L)
                }
            }
        }

        override fun onServicesDiscovered(g: BluetoothGatt, status: Int) {
            if (!running) return
            if (status != BluetoothGatt.GATT_SUCCESS) {
                failStartAsync(Exception("Service discovery failed: $status"))
                g.disconnect()
                return
            }
            val service = g.getService(RoyBleProfile.SERVICE_UUID) ?: run {
                failStartAsync(Exception("Roy BLE service not found"))
                g.disconnect()
                return
            }
            val rx = service.getCharacteristic(RoyBleProfile.RX_CHARACTERISTIC_UUID)
            val tx = service.getCharacteristic(RoyBleProfile.TX_CHARACTERISTIC_UUID)
            if (rx == null || tx == null) {
                failStartAsync(Exception("Roy BLE characteristics not found"))
                g.disconnect()
                return
            }
            synchronized(lock) { clientRxCharacteristic = rx }
            @Suppress("DEPRECATION")
            g.setCharacteristicNotification(tx, true)
            val cccd = tx.getDescriptor(CCCD_UUID)
            if (cccd == null) {
                markClientReady()
                return
            }
            try {
                // Deprecated API возвращает Unit; результат придёт в
                // onDescriptorWrite. Отсутствие callback — ошибка связи.
                g.writeDescriptor(cccd, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE)
            } catch (e: Exception) {
                failStartAsync(e)
            }
        }

        override fun onDescriptorWrite(
            g: BluetoothGatt,
            descriptor: BluetoothGattDescriptor,
            status: Int,
        ) {
            if (descriptor.uuid != CCCD_UUID) return
            if (status == BluetoothGatt.GATT_SUCCESS) {
                markClientReady()
            } else {
                failStartAsync(Exception("CCCD write failed: $status"))
            }
        }

        override fun onMtuChanged(g: BluetoothGatt, mtu: Int, status: Int) {
            if (status == BluetoothGatt.GATT_SUCCESS && mtu >= DEFAULT_MTU) {
                negotiatedMtu = mtu
                DiagLog.i(TAG, "MTU negotiated: $mtu")
            }
        }

        override fun onCharacteristicWrite(
            g: BluetoothGatt,
            characteristic: BluetoothGattCharacteristic,
            status: Int,
        ) {
            if (characteristic.uuid != RoyBleProfile.RX_CHARACTERISTIC_UUID) return
            handleFrameResult(
                status == BluetoothGatt.GATT_SUCCESS,
                Exception("GATT write failed: $status"),
            )
        }

        override fun onCharacteristicChanged(
            g: BluetoothGatt,
            characteristic: BluetoothGattCharacteristic,
            value: ByteArray,
        ) {
            if (characteristic.uuid == RoyBleProfile.TX_CHARACTERISTIC_UUID) {
                onClientNotification(value)
            }
        }

        @Suppress("DEPRECATION")
        override fun onCharacteristicChanged(
            g: BluetoothGatt,
            characteristic: BluetoothGattCharacteristic,
        ) {
            if (characteristic.uuid != RoyBleProfile.TX_CHARACTERISTIC_UUID) return
            val value = characteristic.value ?: return
            onClientNotification(value)
        }
    }

    private fun markClientReady() {
        synchronized(lock) {
            if (!connected || !running) return
            clientReady = true
        }
        signalReady()
    }

    private fun onClientNotification(value: ByteArray) {
        val complete = synchronized(lock) { clientInboundFraming.accept(value) }
        if (complete != null) onMessageReceived?.invoke(complete)
    }

    private val serverCallback = object : BluetoothGattServerCallback() {
        override fun onCharacteristicWriteRequest(
            device: BluetoothDevice,
            requestId: Int,
            characteristic: BluetoothGattCharacteristic,
            preparedWrite: Boolean,
            responseNeeded: Boolean,
            offset: Int,
            value: ByteArray?,
        ) {
            val server = gattServer
            if (characteristic.uuid != RoyBleProfile.RX_CHARACTERISTIC_UUID ||
                preparedWrite || offset != 0 || value == null
            ) {
                if (responseNeeded) {
                    server?.sendResponse(
                        device,
                        requestId,
                        BluetoothGatt.GATT_REQUEST_NOT_SUPPORTED,
                        0,
                        null,
                    )
                }
                return
            }
            val complete = synchronized(lock) {
                serverFraming.getOrPut(device.address) { BleFraming() }.accept(value)
            }
            if (responseNeeded) {
                server?.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, 0, null)
            }
            if (complete != null) onMessageReceived?.invoke(complete)
        }

        override fun onDescriptorWriteRequest(
            device: BluetoothDevice,
            requestId: Int,
            descriptor: BluetoothGattDescriptor,
            preparedWrite: Boolean,
            responseNeeded: Boolean,
            offset: Int,
            value: ByteArray?,
        ) {
            val server = gattServer
            if (descriptor.uuid != CCCD_UUID || preparedWrite || offset != 0 || value == null) {
                if (responseNeeded) {
                    server?.sendResponse(
                        device,
                        requestId,
                        BluetoothGatt.GATT_REQUEST_NOT_SUPPORTED,
                        0,
                        null,
                    )
                }
                return
            }
            val enabled = value.contentEquals(BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE) ||
                value.contentEquals(BluetoothGattDescriptor.ENABLE_INDICATION_VALUE)
            synchronized(lock) {
                if (enabled) {
                    subscribedCentrals[device.address] = device
                } else {
                    subscribedCentrals.remove(device.address)
                }
            }
            if (responseNeeded) {
                server?.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, 0, null)
            }
            if (enabled) signalReady()
        }

        override fun onNotificationSent(device: BluetoothDevice, status: Int) {
            val active = synchronized(lock) { activeWrite }
            if (active?.toServerCentral?.address != device.address) return
            handleFrameResult(
                status == BluetoothGatt.GATT_SUCCESS,
                Exception("GATT notification failed: $status"),
            )
        }

        override fun onConnectionStateChange(
            device: BluetoothDevice,
            status: Int,
            newState: Int,
        ) {
            when (newState) {
                BluetoothProfile.STATE_CONNECTED -> DiagLog.i(TAG, "Server: client connected")
                BluetoothProfile.STATE_DISCONNECTED -> {
                    synchronized(lock) {
                        subscribedCentrals.remove(device.address)
                        serverFraming.remove(device.address)
                    }
                    DiagLog.i(TAG, "Server: client disconnected")
                }
            }
        }
    }

    override fun send(data: ByteArray, onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        if (data.isEmpty()) {
            onError(Exception("Empty payload"))
            return
        }
        var immediateError: Exception? = null
        var start: PendingWrite? = null
        synchronized(lock) {
            if (!running) {
                immediateError = Exception("Transport not running")
            } else {
                val hasClient = connected && clientReady && gatt != null &&
                    clientRxCharacteristic != null
                // Рассылаем всем доступным соседям: одному GATT-client
                // (если он готов) и всем подписанным централам сервера.
                val targets = ArrayList<BluetoothDevice?>()
                if (hasClient) targets.add(null)
                if (gattServer != null && serverTxCharacteristic != null) {
                    targets.addAll(subscribedCentrals.values)
                }
                if (targets.isEmpty()) {
                    immediateError = Exception("Not connected")
                } else {
                    if (targets.size == 1) {
                        val target = targets[0]
                        val frames = outboundFraming.chunk(
                            data,
                            if (target == null) negotiatedMtu else DEFAULT_MTU,
                        )
                        val pending = PendingWrite(frames, target, onSuccess, onError)
                        if (activeWrite == null) {
                            activeWrite = pending
                            start = pending
                        } else {
                            writeQueue.addLast(pending)
                        }
                    } else {
                        var remaining = targets.size
                        var anySuccess = false
                        var firstError: Exception? = null
                        fun complete(success: Boolean, error: Exception?) {
                            if (success) {
                                anySuccess = true
                            } else if (firstError == null) {
                                firstError = error
                            }
                            remaining -= 1
                            if (remaining == 0) {
                                if (anySuccess) {
                                    onSuccess()
                                } else {
                                    onError(firstError ?: Exception("All BLE links failed"))
                                }
                            }
                        }
                        for (target in targets) {
                            // MTU согласован только с GATT-client соединением;
                            // централам шлём кадры под безопасный минимум.
                            val frames = outboundFraming.chunk(
                                data,
                                if (target == null) negotiatedMtu else DEFAULT_MTU,
                            )
                            val pending = PendingWrite(
                                frames,
                                target,
                                { complete(true, null) },
                                { error -> complete(false, error) },
                            )
                            if (activeWrite == null) {
                                activeWrite = pending
                                if (start == null) start = pending
                            } else {
                                writeQueue.addLast(pending)
                            }
                        }
                    }
                }
            }
        }
        immediateError?.let { onError(it) }
        start?.let { writeNextFrame(it) }
    }

    /** Отправляет следующий кадр активной передачи; ждёт GATT callback. */
    private fun writeNextFrame(item: PendingWrite) {
        val frame: ByteArray
        val serverDevice: BluetoothDevice?
        synchronized(lock) {
            if (!running || activeWrite !== item) return
            if (item.index >= item.frames.size) {
                handleFrameResult(true, Exception("unexpected end"))
                return
            }
            frame = item.frames[item.index]
            serverDevice = item.toServerCentral
        }
        try {
            if (serverDevice == null) {
                val g = gatt
                val rx = clientRxCharacteristic
                if (g == null || rx == null || !clientReady) {
                    handleFrameResult(false, Exception("GATT client not ready"))
                    return
                }
                val accepted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    g.writeCharacteristic(
                        rx,
                        frame,
                        BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT,
                    ) == BluetoothStatusCodes.SUCCESS
                } else {
                    @Suppress("DEPRECATION")
                    rx.writeType = BluetoothGattCharacteristic.WRITE_TYPE_DEFAULT
                    @Suppress("DEPRECATION")
                    rx.value = frame
                    @Suppress("DEPRECATION")
                    g.writeCharacteristic(rx)
                }
                if (!accepted) handleFrameResult(false, Exception("GATT write rejected"))
            } else {
                val server = gattServer
                val tx = serverTxCharacteristic
                if (server == null || tx == null) {
                    handleFrameResult(false, Exception("GATT server not ready"))
                    return
                }
                val accepted = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                    server.notifyCharacteristicChanged(
                        serverDevice,
                        tx,
                        false,
                        frame,
                    ) == BluetoothStatusCodes.SUCCESS
                } else {
                    @Suppress("DEPRECATION")
                    tx.value = frame
                    @Suppress("DEPRECATION")
                    server.notifyCharacteristicChanged(serverDevice, tx, false)
                }
                if (!accepted) handleFrameResult(false, Exception("GATT notify rejected"))
            }
        } catch (e: Exception) {
            handleFrameResult(false, e)
        }
    }

    /** Вызывается один раз на кадр: успех двигает очередь, ошибка — onError. */
    private fun handleFrameResult(success: Boolean, error: Exception) {
        var completed: PendingWrite? = null
        var failed: PendingWrite? = null
        var next: PendingWrite? = null
        synchronized(lock) {
            val item = activeWrite ?: return
            if (success) {
                item.index += 1
                if (item.index >= item.frames.size) {
                    completed = item
                    activeWrite = writeQueue.pollFirst()
                    next = activeWrite
                } else {
                    next = item
                }
            } else {
                failed = item
                activeWrite = writeQueue.pollFirst()
                next = activeWrite
            }
        }
        completed?.let { done -> mainHandler.post { done.onSuccess() } }
        failed?.let { bad -> mainHandler.post { bad.onError(error) } }
        next?.let { writeNextFrame(it) }
    }

    override fun setOnMessageReceived(handler: (ByteArray) -> Unit) {
        onMessageReceived = handler
    }

    override fun isRunning(): Boolean = synchronized(lock) {
        running && (clientReady || selectedServerCentralLocked() != null)
    }

    private fun selectedServerCentralLocked(): BluetoothDevice? = subscribedCentrals.values.firstOrNull()

    @SuppressLint("MissingPermission")
    override fun stop() {
        running = false
        mainHandler.removeCallbacks(scanTimeoutRunnable)
        mainHandler.removeCallbacks(scanRestartRunnable)
        stopClientScan(adapter)
        try {
            advertiseCallback?.let { leAdvertiser?.stopAdvertising(it) }
        } catch (_: Exception) {
        }
        advertiseCallback = null
        leAdvertiser = null
        synchronized(lock) {
            activeWrite?.let { pending ->
                mainHandler.post { pending.onError(Exception("Transport stopped")) }
            }
            activeWrite = null
            while (true) {
                val pending = writeQueue.pollFirst() ?: break
                mainHandler.post { pending.onError(Exception("Transport stopped")) }
            }
            connecting = false
            connected = false
            clientReady = false
            clientRxCharacteristic = null
            clientInboundFraming.reset()
            subscribedCentrals.clear()
            serverFraming.clear()
            gatt?.let { old ->
                try {
                    old.disconnect()
                    old.close()
                } catch (_: Exception) {
                }
            }
            gatt = null
            gattServer?.let { server ->
                try {
                    server.close()
                } catch (_: Exception) {
                }
            }
            gattServer = null
            serverTxCharacteristic = null
        }
    }
}
