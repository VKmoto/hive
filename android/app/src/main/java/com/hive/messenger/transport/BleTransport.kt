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
import android.bluetooth.le.AdvertiseCallback
import android.bluetooth.le.AdvertiseData
import android.bluetooth.le.AdvertiseSettings
import android.bluetooth.le.BluetoothLeAdvertiser
import android.bluetooth.le.ScanCallback
import android.bluetooth.le.ScanResult
import android.bluetooth.le.ScanSettings
import android.content.Context
import android.os.Build
import android.util.Log

/**
 * BLE-транспорт roy (спецификация v2.1, раздел 2.1).
 *
 * Роль: simultaneous — узел и рекламирует сервис (接受 подключений), и
 * подключается к другим узлам (отправка). Готовые кадры
 * ([BleFraming]) пишутся в RX-характеристику удалённого узла; входящие
 * из TX-характеристики кадры собираются тем же [BleFraming].
 *
 * Этот класс — обвязка Android BLE API; кадрирование и сборка вынесены
 * в [BleFraming] (чистая логика).
 */
class BleTransport(private val context: Context) : Transport {

    override val id: String = "ble"

    private val bluetoothManager =
        context.getSystemService(Context.BLUETOOTH_SERVICE) as BluetoothManager
    private val adapter: BluetoothAdapter? = bluetoothManager.adapter

    // --- Серверная часть (advertising + приём) ---
    private var gattServer: BluetoothGattServer? = null
    private var advertiseCallback: AdvertiseCallback? = null
    private var leAdvertiser: BluetoothLeAdvertiser? = null

    // --- Клиентская часть (подключение + отправка) ---
    private var gatt: BluetoothGatt? = null
    private var remoteDevice: BluetoothDevice? = null
    private var connected = false
    private var connecting = false

    private var onMessageReceived: ((ByteArray) -> Unit)? = null
    private var onStartSuccess: (() -> Unit)? = null
    private var onStartError: ((Exception) -> Unit)? = null

    // Кадрирование входящих (из TX удалённого узла) и исходящих.
    private val inboundFraming = BleFraming()
    private val outboundFraming = BleFraming()

    /** Последний MTU, согласованный с удалённым узлом. */
    private var negotiatedMtu = DEFAULT_MTU

    companion object {
        private const val TAG = "RoyBle"

        /** MTU по умолчанию (ATT). */
        private const val DEFAULT_MTU = 23

        /** Клиентская настройка сканирования. */
        private const val SCAN_TIMEOUT_MS = 10_000L
    }

    override fun start(onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        onStartSuccess = onSuccess
        onStartError = onError

        val bluetoothAdapter = adapter
        if (bluetoothAdapter == null) {
            onError(Exception("Bluetooth adapter not available"))
            return
        }
        if (!bluetoothAdapter.isEnabled) {
            onError(Exception("Bluetooth is not enabled"))
            return
        }

        // 1. Запускаем GATT-сервер (advertising + приём).
        startServer(bluetoothAdapter, onError)

        // 2. Сканируем соседей и подключаемся к первому найденному Roy-узлу.
        startClientScan(bluetoothAdapter, onError)
    }

    @SuppressLint("MissingPermission")
    private fun startServer(bluetoothAdapter: BluetoothAdapter, onError: (Exception) -> Unit) {
        try {
            gattServer = bluetoothManager.openGattServer(context, serverCallback)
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
            // Дескриптор CCCD для TX, чтобы удалённый узел мог подписаться.
            val cccd = BluetoothGattDescriptor(
                java.util.UUID.fromString("00002902-0000-1000-8000-00805f9b34fb"),
                BluetoothGattDescriptor.PERMISSION_WRITE,
            )
            tx.addDescriptor(cccd)
            service.addCharacteristic(rx)
            service.addCharacteristic(tx)
            gattServer?.addService(service)

            // Advertising: имя сервиса + 128-bit UUID сервиса.
            // Рекламирует BluetoothLeAdvertiser: у GATT-сервера advertise нет —
            // advertising это отдельная роль Bluetooth-стека.
            val settings = AdvertiseSettings.Builder()
                .setAdvertiseMode(AdvertiseSettings.ADVERTISE_MODE_BALANCED)
                .setTxPowerLevel(AdvertiseSettings.ADVERTISE_TX_POWER_HIGH)
                .setTimeout(0)
                .build()
            val data = AdvertiseData.Builder()
                .setIncludeDeviceName(true)
                .addServiceUuid(
                    android.os.ParcelUuid(RoyBleProfile.SERVICE_UUID),
                )
                .build()
            val advertiser = bluetoothAdapter.bluetoothLeAdvertiser
            if (advertiser == null) {
                onError(Exception("BLE advertiser not available"))
                return
            }
            leAdvertiser = advertiser
            advertiseCallback = object : AdvertiseCallback() {
                override fun onStartSuccess(settingsInEffect: AdvertiseSettings) {
                    Log.i(TAG, "Advertising started")
                }

                override fun onStartFailure(errorCode: Int) {
                    Log.w(TAG, "Advertising failed: $errorCode")
                }
            }
            advertiser.startAdvertising(settings, data, advertiseCallback)
        } catch (e: SecurityException) {
            onError(e)
        }
    }

    @SuppressLint("MissingPermission")
    private fun startClientScan(bluetoothAdapter: BluetoothAdapter, onError: (Exception) -> Unit) {
        try {
            val scanner = bluetoothAdapter.bluetoothLeScanner
            if (scanner == null) {
                onError(Exception("BLE scanner not available"))
                return
            }
            val settings = ScanSettings.Builder()
                .setScanMode(ScanSettings.SCAN_MODE_LOW_LATENCY)
                .build()
            scanner.startScan(arrayOf(scanCallback), settings, null)
        } catch (e: SecurityException) {
            onError(e)
        }
    }

    private val scanCallback = object : ScanCallback() {
        @SuppressLint("MissingPermission")
        override fun onScanResult(callbackType: Int, result: ScanResult) {
            val device = result.device
            // Фильтруем по UUID сервиса в advertising-данных.
            val record = result.scanRecord ?: return
            val serviceUuids = record.serviceUuids ?: return
            if (serviceUuids.any { it.uuid == RoyBleProfile.SERVICE_UUID }) {
                // Тот же scanner, что и в startClientScan: новый экземпляр не
                // остановит сканирование первого.
                adapter?.bluetoothLeScanner?.stopScan(this)
                connectToDevice(device)
            }
        }
    }

    @SuppressLint("MissingPermission")
    private fun connectToDevice(device: BluetoothDevice) {
        if (connected || connecting) return
        connecting = true
        remoteDevice = device
        gatt = device.connectGatt(context, false, gattCallback)
    }

    private val gattCallback = object : BluetoothGattCallback() {
        override fun onConnectionStateChange(g: BluetoothGatt, status: Int, newState: Int) {
            when (newState) {
                BluetoothProfile.STATE_CONNECTED -> {
                    connecting = false
                    connected = true
                    Log.i(TAG, "Connected to ${g.device.address}")
                    // Запускаем discovery сервисов и согласуем MTU.
                    g.discoverServices()
                    g.requestMtu(517)
                    onStartSuccess?.invoke()
                }
                BluetoothProfile.STATE_DISCONNECTED -> {
                    connecting = false
                    connected = false
                    inboundFraming.reset()
                    outboundFraming.reset()
                    Log.i(TAG, "Disconnected from ${g.device.address}")
                }
            }
        }

        override fun onServicesDiscovered(g: BluetoothGatt, status: Int) {
            if (status != BluetoothGatt.GATT_SUCCESS) {
                onStartError?.invoke(Exception("Service discovery failed: $status"))
                return
            }
            // Подписываемся на уведомления TX-характеристики удалённого узла.
            val service = g.getService(RoyBleProfile.SERVICE_UUID) ?: return
            val tx = service.getCharacteristic(RoyBleProfile.TX_CHARACTERISTIC_UUID) ?: return
            g.setCharacteristicNotification(tx, true)
            val cccd = tx.getDescriptor(
                java.util.UUID.fromString("00002902-0000-1000-8000-00805f9b34fb"),
            )
            cccd?.let { g.writeDescriptor(it, BluetoothGattDescriptor.ENABLE_NOTIFICATION_VALUE) }
        }

        override fun onMtuChanged(g: BluetoothGatt, mtu: Int, status: Int) {
            if (status == BluetoothGatt.GATT_SUCCESS) {
                negotiatedMtu = mtu
                Log.i(TAG, "MTU negotiated: $mtu")
            }
        }

        override fun onCharacteristicChanged(
            g: BluetoothGatt,
            characteristic: BluetoothGattCharacteristic,
        ) {
            if (characteristic.uuid == RoyBleProfile.TX_CHARACTERISTIC_UUID) {
                val value = characteristic.value
                val message = inboundFraming.accept(value)
                if (message != null) {
                    onMessageReceived?.invoke(message)
                }
            }
        }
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
            if (characteristic.uuid == RoyBleProfile.RX_CHARACTERISTIC_UUID && value != null) {
                val message = inboundFraming.accept(value)
                if (message != null) {
                    onMessageReceived?.invoke(message)
                }
            }
            if (responseNeeded) {
                gattServer?.sendResponse(device, requestId, BluetoothGatt.GATT_SUCCESS, offset, value)
            }
        }

        override fun onConnectionStateChange(device: BluetoothDevice, status: Int, newState: Int) {
            when (newState) {
                BluetoothProfile.STATE_CONNECTED -> Log.i(TAG, "Server: client connected")
                BluetoothProfile.STATE_DISCONNECTED -> {
                    Log.i(TAG, "Server: client disconnected")
                    inboundFraming.reset()
                }
            }
        }
    }

    @SuppressLint("MissingPermission")
    override fun send(data: ByteArray, onSuccess: () -> Unit, onError: (Exception) -> Unit) {
        val g = gatt
        if (!connected || g == null) {
            onError(Exception("Not connected"))
            return
        }
        // Кадрируем под согласованный MTU и пишем каждый кадр в RX.
        val frames = outboundFraming.chunk(data, negotiatedMtu)
        val service = g.getService(RoyBleProfile.SERVICE_UUID)
        val rx = service?.getCharacteristic(RoyBleProfile.RX_CHARACTERISTIC_UUID)
        if (rx == null) {
            onError(Exception("RX characteristic not found"))
            return
        }
        var error: Exception? = null
        for (frame in frames) {
            rx.writeType = BluetoothGattCharacteristic.WRITE_TYPE_NO_RESPONSE
            rx.value = frame
            val status = g.writeCharacteristic(rx)
            if (!status) {
                error = Exception("writeCharacteristic failed")
                break
            }
        }
        if (error == null) {
            onSuccess()
        } else {
            onError(error!!)
        }
    }

    override fun setOnMessageReceived(handler: (ByteArray) -> Unit) {
        onMessageReceived = handler
    }

    override fun isRunning(): Boolean = connected || gattServer != null

    override fun stop() {
        try {
            advertiseCallback?.let { callback ->
                leAdvertiser?.stopAdvertising(callback)
            }
            gattServer?.close()
            gatt?.close()
            adapter?.bluetoothLeScanner?.stopScan(scanCallback)
        } catch (e: SecurityException) {
            Log.w(TAG, "Stop failed: ${e.message}")
        } finally {
            leAdvertiser = null
            advertiseCallback = null
            gattServer = null
            gatt = null
            connected = false
            connecting = false
            inboundFraming.reset()
            outboundFraming.reset()
        }
    }
}
