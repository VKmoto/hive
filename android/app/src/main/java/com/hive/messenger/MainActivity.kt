package com.hive.messenger

import android.content.Context
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.BackHandler
import androidx.activity.compose.setContent
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Icon
import androidx.compose.material3.Button
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.IconButton
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.VpnKey
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.getValue
import androidx.compose.runtime.setValue
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import androidx.core.view.WindowInsetsControllerCompat
import com.hive.messenger.ui.theme.RoyTheme
import com.hive.messenger.core.Dedup
import com.hive.messenger.core.DeliveryRegistry
import com.hive.messenger.core.PersistentOutbox
import com.hive.messenger.core.Outbox
import com.hive.messenger.core.QueueLimits
import com.hive.messenger.core.Group
import com.hive.messenger.core.Message
import com.hive.messenger.core.MessageType
import com.hive.messenger.core.Priority
import com.hive.messenger.core.Route
import com.hive.messenger.core.TransportAvailability
import com.hive.messenger.core.decodeMessage
import com.hive.messenger.core.encodeMessage
import com.hive.messenger.core.createInvite
import com.hive.messenger.core.generateInviteQr
import com.hive.messenger.core.QrMatrix
import com.hive.messenger.core.route
import com.hive.messenger.core.Storage
import com.hive.messenger.ui.chat.ChatScreen
import com.hive.messenger.ui.chat.rememberChatState
import com.hive.messenger.ui.chats.ChatsScreen
import com.hive.messenger.ui.chats.rememberChatsState
import com.hive.messenger.ui.components.RoyWallpaper
import com.hive.messenger.ui.create.CreateGroupScreen
import com.hive.messenger.ui.create.rememberCreateGroupState
import com.hive.messenger.ui.dm.DmScreen
import com.hive.messenger.ui.dm.rememberDmState
import com.hive.messenger.ui.join.JoinGroupScreen
import com.hive.messenger.ui.join.rememberJoinGroupState
import com.hive.messenger.ui.settings.SettingsScreen
import com.hive.messenger.ui.settings.rememberSettingsState
import com.hive.messenger.core.DirectMessageStore
import com.hive.messenger.core.GroupVault
import com.hive.messenger.core.IdentityStore
import com.hive.messenger.core.IdentityBlobs
import com.hive.messenger.core.IdentityKeyPair
import com.hive.messenger.core.DagStore
import com.hive.messenger.core.SenderKeysStore
import com.hive.messenger.core.MembershipLog
import com.hive.messenger.core.ModerationLedger
import com.hive.messenger.core.PluginSessionStore
import com.hive.messenger.core.PluginMessageStore
import com.hive.messenger.core.generateIdentityKeypair
import com.hive.messenger.core.generateMlKemKeypair
import com.hive.messenger.core.generateMlDsaKeypair
import com.hive.messenger.transport.BleFraming
import com.hive.messenger.transport.BleTransport
import com.hive.messenger.transport.WifiDirectTransport
import com.hive.messenger.transport.WssTransport
import com.hive.messenger.transport.TransportMode
import com.hive.messenger.transport.TransportStatus
import com.hive.messenger.diagnostics.DiagnosticsLog
import com.hive.messenger.diagnostics.DiagLog
import com.hive.messenger.core.relayTopicId

// Изолированный relay; публичный TLS завершает Nginx Proxy Manager.
private val ROY_RELAY_URLS: List<String> = listOf("wss://relay.aikeybot.ru/roy")

/**
 * Точка входа клиента «Рой».
 *
 * Этап 0 — скелет UI (спецификация v2.1, раздел 11): список чатов и групп,
 * игровой фронтенд и менеджер плагинов появятся на этапах 1 и 7.
 *
 * Smoke test: загружаем Rust-ядро и вызываем методы Outbox для проверки
 * связки Kotlin ↔ Rust через uniffi/JNA.
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        configureImmersiveNavigation()
        if ((applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0 &&
            intent.getBooleanExtra("roy_wreq_probe", false)
        ) {
            Thread {
                val result = try {
                    com.hive.messenger.transport.WreqNative.probe("relay.aikeybot.ru")
                } catch (error: Throwable) {
                    "ERR: ${error.javaClass.name}: ${error.message}"
                }
                android.util.Log.i("RoyWreq", "native JNI probe: $result")
            }.start()
        }
        if ((applicationInfo.flags and android.content.pm.ApplicationInfo.FLAG_DEBUGGABLE) != 0 &&
            intent.getBooleanExtra("roy_wreq_fingerprint", false)
        ) {
            Thread {
                val result = try {
                    com.hive.messenger.transport.WreqNative.fingerprint()
                } catch (error: Throwable) {
                    "ERR: ${error.javaClass.name}: ${error.message}"
                }
                android.util.Log.i("RoyWreq", "native JNI fingerprint: $result")
            }.start()
        }

        // Smoke test: load the Rust core library and call a simple method.
        // If this fails, the app will crash on startup with a clear error.
        try {
            System.loadLibrary("roy_core")
            val outbox = Outbox(QueueLimits(500uL, 2097152uL, 50uL))
            android.util.Log.i("RoySmoke", "Outbox created, len=${outbox.len()}")
        } catch (e: Exception) {
            android.util.Log.e("RoySmoke", "Failed to load roy_core", e)
            throw e
        }

        setContent {
            RoyTheme(darkTheme = true) {
                Surface(modifier = Modifier.fillMaxSize()) {
                    RoyApp()
                }
            }
        }
    }

    /**
     * Скрывает только системную navigation bar, оставляя статус-бар и вырез
     * в обычном layout. Панель навигации возвращается свайпом от нижнего
     * края и снова скрывается; прозрачный цвет не даёт белой полосы.
     */
    private fun configureImmersiveNavigation() {
        @Suppress("DEPRECATION")
        window.navigationBarColor = android.graphics.Color.TRANSPARENT
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.Q) {
            @Suppress("DEPRECATION")
            window.isNavigationBarContrastEnforced = false
        }
        val controller = WindowCompat.getInsetsController(window, window.decorView)
        controller.systemBarsBehavior =
            WindowInsetsControllerCompat.BEHAVIOR_SHOW_TRANSIENT_BARS_BY_SWIPE
        controller.hide(WindowInsetsCompat.Type.navigationBars())
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) configureImmersiveNavigation()
    }
}

/**
 * Корневой экран: список чатов и чат (этап 1, spec §11).
 *
 * Хранилище [Storage] инициализируется один раз. BLE-транспорт
 * ([BleTransport]) запускается при первом показе чата; входящие сообщения
 * декодируются ядром и сохраняются в хранилище активного чата.
 */
@Composable
fun RoyApp() {
    val context = LocalContext.current
    val profileStore = remember { ProfileStore(context) }
    val preferences = remember {
        context.getSharedPreferences("roy_preferences", android.content.Context.MODE_PRIVATE)
    }
    var transportMode by remember {
        mutableStateOf(
            runCatching {
                TransportMode.valueOf(
                    preferences.getString("transport_mode", TransportMode.AUTO.name)
                        ?: TransportMode.AUTO.name,
                )
            }.getOrDefault(TransportMode.AUTO),
        )
    }
    remember(context) {
        DiagnosticsLog.initialize(context)
        DiagLog.i("RoyApp", "UI initialized")
    }
    val smokeTestResult = remember { runSmokeTest() }

    // Хранилище сообщений: путь в приватной директории приложения.
    val storage = remember {
        val dbPath = context.getDatabasePath("roy.db").absolutePath
        Storage.open(dbPath)
    }

    // BLE-транспорт: один на всё приложение.
    val transport = remember { BleTransport(context) }

    // Wi-Fi Direct транспорт: для bulk-медиа (фото, файлы, видео).
    // Запускается параллельно с BLE; drain использует Wi-Fi Direct для bulk,
    // BLE для high-приоритета.
    val wifiTransport = remember { WifiDirectTransport(context) }

    // Очередь store-and-forward (персистентная, spec §5.1) и дедупликация
    // (spec §5.2): общие на всё приложение, создаются один раз. Очередь
    // хранится в SQLite и переживает рестарт приложения.
    val outbox = remember {
        val dbPath = context.getDatabasePath("roy_outbox.db").absolutePath
        PersistentOutbox.open(dbPath)
    }
    val dedup = remember {
        val dbPath = context.getDatabasePath("roy_dedup.db").absolutePath
        Dedup.open(dbPath)
    }
    // Реестр подтверждений доставки/прочтения (spec §5.5): кто получил и
    // прочитал каждое сообщение. Для индикаторов ✓/✓✓ и меню «Посмотрели».
    val deliveryRegistry = remember {
        val dbPath = context.getDatabasePath("roy_delivery.db").absolutePath
        DeliveryRegistry.open(dbPath)
    }

    // Хранилище учётных данных групп (spec §7): group_id, пароль, эпоха.
    // Нужно для вывода ключа шифрования mesh-пакетов при каждом запуске.
    val groupVault = remember {
        val dbPath = context.getDatabasePath("roy_vault.db").absolutePath
        GroupVault.open(dbPath)
    }

    // Хранилище identity keypair участника (этап 17, MLS): X25519 keypair
    // для ECDH-шифрования DM + Ed25519 для подписи PublicKeyExchange.
    // Один keypair на устройство (модель Signal). Приватные ключи шифруются
    // AES-256-GCM ключом из Android Keystore (Non-extractable, TEE/StrongBox):
    // в БД хранятся только ciphertext-блобы, Rust-ядро их не расшифровывает.
    val identityStore = remember {
        val dbPath = context.getDatabasePath("roy_identity.db").absolutePath
        IdentityStore.open(dbPath)
    }
    val identityKeyPair = remember {
        try {
            loadOrCreateIdentityKeyPair(identityStore)
        } catch (e: Exception) {
            val frames = e.stackTrace.take(4).joinToString(" <- ") { frame ->
                "${frame.className.substringAfterLast('.')}.${frame.methodName}:${frame.lineNumber}"
            }
            DiagLog.e(
                "RoyIdentity",
                "load/create failed ${e.javaClass.name}: ${e.message}; $frames",
            )
            null
        }
    }

    // DM-адрес — X25519 public key устройства в hex, не зависит от группы.
    // Group-scoped peer_id вычисляется внутри ChatState по chatId.
    val selfDmAddress = remember(identityKeyPair) {
        identityKeyPair?.let { dmAddress(it.publicKey) } ?: ""
    }

    // Хранилище личных сообщений (DM, spec §7): отдельная сущность,
    // шифрование at rest **устройство-специфичным** ключом (этап 17, MLS).
    // Ключ выводится из device_secret (X25519 secret_key, расшифрованный
    // в RAM из Android Keystore) и device_public_key (для соли). Каждый
    // участник шифрует свои DM только своим ключом; другой участник,
    // получивший БД, не может её расшифровать (у него нет device_secret).
    val dmStore = remember {
        val dbPath = context.getDatabasePath("roy_dm.db").absolutePath
        val devicePublicKey = identityKeyPair?.publicKey ?: ByteArray(32)
        DirectMessageStore.open(dbPath, com.hive.messenger.directByteBuffer(devicePublicKey))
    }

    // Хранилище DAG (этап 16, spec §23.7): append-only события membership
    // (join/leave/remove/rotate) с топосортировкой и анти-entropy-синхронизацией.
    val dagStore = remember {
        val dbPath = context.getDatabasePath("roy_dag.db").absolutePath
        DagStore.open(dbPath)
    }
    val moderationLedger = remember {
        ModerationLedger.open(context.getDatabasePath("roy_moderation.db").absolutePath)
    }
    val pluginSessionStore = remember {
        PluginSessionStore.open(
            context.getDatabasePath("roy_plugin_sessions.db").absolutePath
        )
    }
    val pluginMessageStore = remember {
        PluginMessageStore.open(
            context.getDatabasePath("roy_plugin_messages.db").absolutePath
        )
    }

    // Sender Keys участников (этап 17): ключи шифруются Android Keystore
    // перед записью в SQLite; ядро хранит непрозрачные blob'ы.
    val senderKeysStore = remember {
        val dbPath = context.getDatabasePath("roy_sender_keys.db").absolutePath
        SenderKeysStore.open(dbPath)
    }

    // Membership-лог (этап 17, spec §23.10): состав группы из join/leave/remove
    // событий DAG с кворумом majority. Голоса — отдельная БД (roy_members.db),
    // ключуется по (group_id, event_id); DAG общий.
    val membershipLog = remember {
        val dagPath = context.getDatabasePath("roy_dag.db").absolutePath
        val votesPath = context.getDatabasePath("roy_members.db").absolutePath
        MembershipLog.open(dagPath, votesPath)
    }

    // Android разрешает только один активный запрос разрешений. Раньше
    // BLE/Wi-Fi/микрофон/камера запускались четырьмя LaunchedEffect
    // одновременно; система отбрасывала часть запросов (на чистой установке
    // камера оставалась запрещённой и QR-сканер не открывался). Все runtime-
    // разрешения запрашиваются одной группой, а камера дозапрашивается по
    // нажатию «Войти по QR».
    val blePermissions = buildList {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.S) {
            add(android.Manifest.permission.BLUETOOTH_SCAN)
            add(android.Manifest.permission.BLUETOOTH_CONNECT)
            add(android.Manifest.permission.BLUETOOTH_ADVERTISE)
        } else {
            add(android.Manifest.permission.ACCESS_FINE_LOCATION)
        }
    }.toTypedArray()
    val wifiPermissions = remember {
        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            arrayOf(android.Manifest.permission.NEARBY_WIFI_DEVICES)
        } else {
            arrayOf(android.Manifest.permission.ACCESS_FINE_LOCATION)
        }
    }
    fun isPermissionGranted(permission: String): Boolean =
        androidx.core.content.ContextCompat.checkSelfPermission(context, permission) ==
            android.content.pm.PackageManager.PERMISSION_GRANTED

    var blePermissionGranted by remember {
        mutableStateOf(blePermissions.all(::isPermissionGranted))
    }
    var wifiPermissionGranted by remember {
        mutableStateOf(wifiPermissions.all(::isPermissionGranted))
    }
    var micPermissionGranted by remember {
        mutableStateOf(isPermissionGranted(android.Manifest.permission.RECORD_AUDIO))
    }
    var cameraPermissionGranted by remember {
        mutableStateOf(isPermissionGranted(android.Manifest.permission.CAMERA))
    }
    var pendingJoinAfterCamera by remember { mutableStateOf(false) }
    val runtimePermissionLauncher = rememberLauncherForActivityResult(
        contract = ActivityResultContracts.RequestMultiplePermissions(),
    ) {
        blePermissionGranted = blePermissions.all(::isPermissionGranted)
        wifiPermissionGranted = wifiPermissions.all(::isPermissionGranted)
        micPermissionGranted = isPermissionGranted(android.Manifest.permission.RECORD_AUDIO)
        cameraPermissionGranted = isPermissionGranted(android.Manifest.permission.CAMERA)
    }

    LaunchedEffect(Unit) {
        val required = (blePermissions.asList() + wifiPermissions.asList() + listOf(
            android.Manifest.permission.RECORD_AUDIO,
            android.Manifest.permission.CAMERA,
        )).distinct()
        val missing = required.filterNot(::isPermissionGranted)
        if (missing.isNotEmpty()) {
            runtimePermissionLauncher.launch(missing.toTypedArray())
        }
    }

    // Навигация: openChatId/openDmPeerId — открытый чат или DM-диалог;
    // null → список чатов. showCreateGroup/showJoinGroup/showSettings — формы.
    var openChatId by remember { mutableStateOf<String?>(null) }
    var openDmPeerId by remember { mutableStateOf<String?>(null) }
    var showCreateGroup by remember { mutableStateOf(false) }
    var showJoinGroup by remember { mutableStateOf(false) }
    var showSettings by remember { mutableStateOf(false) }
    var showGames by remember { mutableStateOf(false) }
    val requestCameraForJoin: () -> Unit = {
        pendingJoinAfterCamera = true
        runtimePermissionLauncher.launch(arrayOf(android.Manifest.permission.CAMERA))
    }
    LaunchedEffect(cameraPermissionGranted, pendingJoinAfterCamera) {
        if (pendingJoinAfterCamera) {
            pendingJoinAfterCamera = false
            if (cameraPermissionGranted) showJoinGroup = true
        }
    }

    val chatsState = rememberChatsState(
        storage,
        dmStore,
        selfDmAddress,
        groupVault,
        membershipLog,
        identityKeyPair?.publicKey,
        profileStore,
    )
    var showWelcome by remember { mutableStateOf(chatsState.items.value.isEmpty()) }

    // Keystore-ключ устройства: используется для шифрования приватных ключей
    // в [IdentityStore] и KEM-секретов пар в [dmStore] (dm_shared_secrets).
    val keystoreKey = remember { getOrCreateKeystoreSecretKey() }
    val wssTransport = remember {
        val keys = identityKeyPair
        if (ROY_RELAY_URLS.isEmpty() || keys == null) null else WssTransport(ROY_RELAY_URLS, keys)
    }
    val transportStatus = remember { mutableStateOf(TransportStatus(false, false)) }
    LaunchedEffect(transport, wifiTransport, wssTransport) {
        while (true) {
            transportStatus.value = TransportStatus(
                meshAvailable = transport.isRunning() || wifiTransport.isRunning(),
                internetAvailable = wssTransport?.isRunning() == true,
            )
            kotlinx.coroutines.delay(500)
        }
    }

    val chatState = rememberChatState(
        storage, openChatId ?: "group-1", transport, wifiTransport, outbox, dedup,
        micPermissionGranted = { micPermissionGranted },
        groupVault = groupVault,
        dmStore = dmStore,
        cameraPermissionGranted = { cameraPermissionGranted },
        identityStore = identityStore,
        identityKeyPair = identityKeyPair,
        deliveryRegistry = deliveryRegistry,
        dagStore = dagStore,
        moderationLedger = moderationLedger,
        senderKeysStore = senderKeysStore,
        membershipLog = membershipLog,
        profileStore = profileStore,
        keystoreEncrypt = { keystoreEncrypt(keystoreKey, it) },
        keystoreDecrypt = { keystoreDecrypt(keystoreKey, it) },
        wssTransport = wssTransport,
        transportModeProvider = { transportMode },
    )
    val createGroupState = rememberCreateGroupState(
        groupVault,
        identityKeyPair = identityKeyPair,
        dagStore = dagStore,
    )
    val joinGroupState = rememberJoinGroupState(
        groupVault,
        identityKeyPair = identityKeyPair,
        dagStore = dagStore,
        moderationLedger = moderationLedger,
    )
    val dmState = rememberDmState(
        dmStore,
        selfDmAddress,
        identityKeyPair,
        preferences,
        pluginSessionStore,
        pluginMessageStore,
    )
    val settingsState = rememberSettingsState(outbox, profileStore)
    val selectTransportMode: (TransportMode) -> Unit = { mode ->
        if (mode != transportMode) {
            transportMode = mode
            preferences.edit().putString("transport_mode", mode.name).apply()
            DiagLog.i("RoyTransport", "manual mode=${mode.name}")
            chatState.drain()
        }
    }
    LaunchedEffect(transportMode) {
        chatState.drain()
    }

    // Связка DM: ChatState отправляет DM через ключ пары (sendDm), DmState
    // уведомляется о приёме и обновляет открытую ленту (onIncomingDm).
    LaunchedEffect(chatState, dmState) {
        chatState.dmListener = { dmId, sender -> dmState.onIncomingDm(dmId, sender) }
        chatState.isDmPeerBlocked = { peer -> dmState.isBlocked(peer) }
        dmState.dmSender = { peer, payload -> chatState.sendDm(peer, payload) }
        dmState.dmIdSender = { peer, id, payload ->
            chatState.sendVisibleDm(peer, payload, id)
        }
        dmState.dmPluginInviteSender = { peer, id, payload ->
            chatState.sendPluginPeerDm(peer, payload, id)
        }
        chatState.pluginInviteControlHandler = { peer, sessionId, pluginId, accept ->
            dmState.resolvePluginInviteControl(peer, sessionId, pluginId, accept)
        }
        chatState.pluginDataHandler = { messageId, peer, sessionId, pluginId, applicationType, payload ->
            dmState.handleIncomingPluginSessionData(
                messageId,
                peer,
                sessionId,
                pluginId,
                applicationType,
                payload,
            )
        }
        com.hive.messenger.plugin.PluginHostRuntime.setSendPluginHandler {
                pluginId, sessionId, applicationType, payload ->
            dmState.sendPluginSessionData(sessionId, pluginId, applicationType, payload)
        }
        com.hive.messenger.plugin.PluginHostRuntime.setHistoryHandler {
                pluginId, sessionId, limit ->
            dmState.pluginHistoryJson(pluginId, sessionId, limit)
        }
        com.hive.messenger.plugin.PluginHostRuntime.setSessionsHandler { pluginId ->
            dmState.pluginSessionIds(pluginId)
        }
        com.hive.messenger.plugin.PluginHostRuntime.setSendDmHandler {
                pluginId, peerId, payload ->
            dmState.sendPluginVisibleDm(peerId, payload)
        }
    }

    // Запуск транспорта после получения разрешений; входящие → активный чат;
    // drain очереди после подключения (spec §5.1). При первом подключении —
    // отправка своего публичного ключа X25519 участникам группы (этап 17, MLS).
    val currentChatState = rememberUpdatedState(chatState)
    val transportUiHandler = remember {
        android.os.Handler(android.os.Looper.getMainLooper())
    }
    DisposableEffect(transport, blePermissionGranted) {
        if (blePermissionGranted) {
            transport.setOnMessageReceived { data ->
                // BLE callback приходит с binder-потока; ChatState/Compose
                // обновляем только на main thread, сохраняя порядок очереди.
                transportUiHandler.post { currentChatState.value.onIncoming(data) }
            }
            transport.start(
                onSuccess = {
                    currentChatState.value.drain()
                    // Отправка публичного ключа при подключении (этап 17, MLS).
                    currentChatState.value.sendPublicKeyExchange()
                    // Обмен манифестами DAG при подключении (этап 16,
                    // анти-entropy): каждый узел сообщает, какими событиями
                    // владеет; недостающие досылаются.
                    currentChatState.value.sendDagManifest()
                },
                onError = { _ -> },
            )
        }
        onDispose {
            transport.stop()
        }
    }

    // Запуск Wi-Fi Direct транспорта после получения разрешений; входящие →
    // активный чат; drain очереди после подключения (bulk-медиа, spec §4.3).
    DisposableEffect(wifiTransport, wifiPermissionGranted) {
        if (wifiPermissionGranted) {
            wifiTransport.setOnMessageReceived { data ->
                // TCP read-loop — фоновый поток; маршалим в main без потери порядка.
                transportUiHandler.post { currentChatState.value.onIncoming(data) }
            }
            wifiTransport.start(
                onSuccess = {
                    currentChatState.value.drain()
                    currentChatState.value.sendPublicKeyExchange()
                    currentChatState.value.sendDagManifest()
                },
                onError = { _ -> },
            )
        }
        onDispose {
            wifiTransport.stop()
        }
    }

    DisposableEffect(wssTransport) {
        val wss = wssTransport
        if (wss != null) {
            wss.setOnMessageReceived { data ->
                transportUiHandler.post { currentChatState.value.onIncoming(data) }
            }
            wss.start(
                onSuccess = {
                    currentChatState.value.drain()
                    currentChatState.value.sendPublicKeyExchange()
                    currentChatState.value.sendDagManifest()
                },
                onError = { _ -> },
            )
        }
        onDispose { wss?.stop() }
    }

    // Подписываемся только на topic открытого группового чата и на личный
    // DM-адрес устройства; релей не видит исходные group_id/peer_id.
    LaunchedEffect(wssTransport, openChatId, openDmPeerId, selfDmAddress) {
        val wss = wssTransport ?: return@LaunchedEffect
        val chatIdForTopic = openChatId
        val topics = buildSet {
            if (!chatIdForTopic.isNullOrBlank()) {
                try {
                    add(relayTopicId(chatIdForTopic))
                } catch (_: Exception) {
                }
            }
            if (!selfDmAddress.isBlank()) {
                try {
                    add(relayTopicId(selfDmAddress))
                } catch (_: Exception) {
                }
            }
        }
        wss.setTopics(topics)
    }

    val atWelcome = openChatId == null && openDmPeerId == null &&
        !showCreateGroup && !showJoinGroup && !showSettings &&
        showWelcome
    Box(modifier = Modifier.fillMaxSize()) {
    if (!atWelcome) RoyWallpaper()
    Column(modifier = Modifier.fillMaxSize()) {
        val currentChatId = openChatId
        val currentDmPeer = openDmPeerId
        val backFromDm: () -> Unit = {
            openDmPeerId = null
            dmState.closePeer()
            chatsState.refresh()
        }
        val backFromJoin: () -> Unit = {
            showJoinGroup = false
        }
        val backFromChat: () -> Unit = {
            openChatId = null
            chatsState.refresh()
        }
        val backTarget = royBackTarget(
            showWelcome, currentChatId, currentDmPeer,
            showCreateGroup, showJoinGroup, showSettings,
        )
        BackHandler(enabled = backTarget != RoyBackTarget.EXIT_TO_SYSTEM) {
            when (backTarget) {
                RoyBackTarget.CLOSE_DM -> backFromDm()
                RoyBackTarget.CLOSE_JOIN -> backFromJoin()
                RoyBackTarget.CLOSE_CREATE -> showCreateGroup = false
                RoyBackTarget.CLOSE_SETTINGS -> showSettings = false
                RoyBackTarget.CHATS -> backFromChat()
                RoyBackTarget.WELCOME -> showWelcome = true
                RoyBackTarget.EXIT_TO_SYSTEM -> Unit
            }
        }
        if (currentDmPeer != null) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 8.dp, start = 8.dp, end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = backFromDm) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = stringResource(R.string.back_button),
                    )
                }
                Text(
                    text = profileStore.dmPeerName(currentDmPeer) ?: currentDmPeer.take(12),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            LaunchedEffect(currentDmPeer) {
                dmState.openPeer(currentDmPeer)
            }
            DmScreen(
                state = dmState,
                selectedTransport = transportMode,
                transportStatus = transportStatus.value,
                onSelectTransportMode = selectTransportMode,
            )
        } else if (showJoinGroup) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 8.dp, start = 8.dp, end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = backFromJoin) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = stringResource(R.string.back_button),
                    )
                }
                Text(
                    text = stringResource(R.string.join_group_button),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            if (cameraPermissionGranted) {
                JoinGroupScreen(
                    state = joinGroupState,
                    onJoined = { groupId ->
                        showJoinGroup = false
                        showWelcome = false
                        openChatId = groupId
                        chatsState.refresh()
                    },
                )
            } else {
                Column(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(16.dp),
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    Text(
                        text = stringResource(R.string.join_group_scan_hint),
                        style = MaterialTheme.typography.bodyMedium,
                    )
                    Spacer(modifier = Modifier.height(12.dp))
                    Button(onClick = requestCameraForJoin) {
                        Text(stringResource(R.string.join_group_allow_camera))
                    }
                }
            }
        } else if (showCreateGroup) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 8.dp, start = 8.dp, end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = { showCreateGroup = false }) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = stringResource(R.string.back_button),
                    )
                }
                Text(
                    text = stringResource(R.string.create_group_button),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            CreateGroupScreen(createGroupState) { groupId ->
                showCreateGroup = false
                openChatId = groupId
                chatsState.refresh()
            }
        } else if (showSettings) {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 8.dp, start = 8.dp, end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = { showSettings = false }) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = stringResource(R.string.back_button),
                    )
                }
                Text(
                    text = stringResource(R.string.settings_title),
                    style = MaterialTheme.typography.titleMedium,
                )
            }
            SettingsScreen(settingsState, identityKeyPair) { showGames = true }
            if (showGames) {
                com.hive.messenger.plugin.PluginGamesDialog(context) { showGames = false }
            }
        } else if (currentChatId == null) {
            ChatsScreen(
                state = chatsState,
                showWelcome = showWelcome,
                onOpenChats = { showWelcome = false },
                onOpenChat = { chatId ->
                    showWelcome = false
                    openChatId = chatId
                },
                onOpenDm = { peerId -> openDmPeerId = peerId },
                onCreateGroup = {
                    showWelcome = false
                    showCreateGroup = true
                },
                onJoinGroup = {
                    showJoinGroup = true
                    if (!cameraPermissionGranted) requestCameraForJoin()
                },
                onOpenSettings = { showSettings = true },
                selectedTransport = transportMode,
                transportStatus = transportStatus.value,
                onSelectTransportMode = selectTransportMode,
            )
        } else {
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .padding(top = 8.dp, start = 8.dp, end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                IconButton(onClick = backFromChat) {
                    Icon(
                        Icons.AutoMirrored.Filled.ArrowBack,
                        contentDescription = stringResource(R.string.back_button),
                    )
                }
                Text(
                    text = currentChatId,
                    style = MaterialTheme.typography.titleMedium,
                    modifier = Modifier.weight(1f),
                )
                // Ротация ключа группы (spec §3, §7): увеличивает эпоху и
                // рассылает group_key_rotate участникам (синхронизация
                // состояния группы, этап 2, раздел 7).
                if (openChatId != null) {
                    IconButton(onClick = { chatState.sendKeyRotate() }) {
                        Icon(
                            Icons.Filled.VpnKey,
                            contentDescription = stringResource(R.string.chat_rotate_key),
                        )
                    }
                }
            }
            ChatScreen(
                state = chatState,
                onOpenDm = { address ->
                    openDmPeerId = address
                    chatsState.refresh()
                },
                selectedTransport = transportMode,
                transportStatus = transportStatus.value,
                onSelectTransportMode = selectTransportMode,
            )
        }

        Text(
            text = smokeTestResult,
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.padding(8.dp),
        )
    }
    }
}

/**
 * Smoke-тест связки Kotlin ↔ Rust через uniffi/JNA (этап 0).
 * Вызывает Outbox, route, Group, Dedup, wire-формат и QR-генерацию.
 */
private fun runSmokeTest(): String {
    return try {
        val outbox = Outbox(QueueLimits(500uL, 2097152uL, 50uL))
        val message = Message(
            id = "smoke-1",
            sender = "alice",
            recipient = "bob",
            messageType = MessageType.TEXT,
            priority = Priority.HIGH,
            payload = byteArrayOf(1, 2, 3),
            sizeBytes = 3uL,
            forwardedFrom = null,
        )
        outbox.push(message)

        // Routing: high priority → BLE (spec §4.2)
        val availability = TransportAvailability(
            ble = true,
            wifiDirect = false,
            wifiAware = false,
            gateway = false,
            internetWss = false,
        )
        val route = route(message, availability)

        // Group: join with password, check epoch
        val group = Group("group-1", "secret")
        val joinResult = group.join("alice", "secret")
        val rotation = group.rotate()

        // Invite: create and generate QR
        val invite = createInvite(
            "group-1",
            group.epoch(),
            "secret",
            (System.currentTimeMillis() / 1000).toULong(),
        )
        val qrPng = try {
            val qrMatrix = generateInviteQr(invite)
            "QR OK: ${qrMatrix.width}x${qrMatrix.width}"
        } catch (e: Exception) {
            "QR ERROR: ${e.message}"
        }

        // Dedup: insert idempotent (персистентный, в памяти для smoke-теста)
        val dedup = Dedup.open(":memory:")
        val isNew1 = dedup.insert("m1")
        val isDup = dedup.insert("m1")

        // Wire format: encode → BLE frames → decode (spec §2.3)
        val encoded = encodeMessage(message)
        val framing = BleFraming()
        val frames = framing.chunk(encoded, mtu = 23)
        var decoded: Message? = null
        for (frame in frames) {
            val complete = framing.accept(frame)
            if (complete != null) {
                decoded = decodeMessage(complete)
            }
        }
        val wireOk = decoded == message

        "Core OK: outbox=${outbox.len()}, route=$route, group=${rotation.epoch}, " +
            "join=$joinResult, dedup=$isNew1/$isDup, wire=$wireOk, $qrPng"
    } catch (e: Exception) {
        "Core ERROR: ${e.message}"
    }
}

// ===== Identity keypair: Android Keystore шифрование (этап 17, MLS) =====

/** Alias ключа Android Keystore для шифрования secret_key. */
private const val IDENTITY_KEY_ALIAS = "roy_identity_key"

/** Возвращает или создаёт SecretKey из Android Keystore (AES-256-GCM,
 *  Non-extractable). Ключ хранится в TEE/StrongBox и **не извлекаем**:
 *  операции шифрования/дешифрования выполняются внутри Keystore. */
private fun getOrCreateKeystoreSecretKey(): javax.crypto.SecretKey {
    val keyStore = java.security.KeyStore.getInstance("AndroidKeyStore")
    keyStore.load(null)
    keyStore.getKey(IDENTITY_KEY_ALIAS, null)?.let { return it as javax.crypto.SecretKey }

    val spec = android.security.keystore.KeyGenParameterSpec.Builder(
        IDENTITY_KEY_ALIAS,
        android.security.keystore.KeyProperties.PURPOSE_ENCRYPT or
            android.security.keystore.KeyProperties.PURPOSE_DECRYPT,
    )
        .setBlockModes(android.security.keystore.KeyProperties.BLOCK_MODE_GCM)
        .setEncryptionPaddings(android.security.keystore.KeyProperties.ENCRYPTION_PADDING_NONE)
        .setKeySize(256)
        .setUserAuthenticationRequired(false)
        .setInvalidatedByBiometricEnrollment(false)
        .build()
    val generator = javax.crypto.KeyGenerator.getInstance("AES", "AndroidKeyStore")
    generator.init(spec)
    return generator.generateKey()
}

/** Шифрует данные AES-256-GCM ключом Keystore. Формат: [nonce (12) || ct || tag]. */
private fun keystoreEncrypt(key: javax.crypto.SecretKey, data: ByteArray): ByteArray {
    // AndroidKeyStore предоставляет неизвлекаемый SecretKey, но не Cipher.
    // Шифр AES/GCM реализует системный JCE-провайдер (Conscrypt); указание
    // "AndroidKeyStore" вторым аргументом на части OEM даёт NoSuchAlgorithm.
    val cipher = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding")
    cipher.init(javax.crypto.Cipher.ENCRYPT_MODE, key)
    val nonce = cipher.iv // 12 байт, генерируется Keystore
    val ct = cipher.doFinal(data)
    return nonce + ct
}

/** Дешифрует данные AES-256-GCM ключом Keystore. Формат: [nonce (12) || ct || tag]. */
private fun keystoreDecrypt(key: javax.crypto.SecretKey, blob: ByteArray): ByteArray {
    require(blob.size > 12) { "ciphertext blob too short" }
    val cipher = javax.crypto.Cipher.getInstance("AES/GCM/NoPadding")
    val spec = javax.crypto.spec.GCMParameterSpec(128, blob, 0, 12)
    cipher.init(javax.crypto.Cipher.DECRYPT_MODE, key, spec)
    return cipher.doFinal(blob, 12, blob.size - 12)
}

/** Загружает существующий keypair или генерирует новый. Приватные ключи
 *  шифруются Keystore-ключом перед записью в [IdentityStore]; в БД хранятся
 *  только ciphertext-блобы. Возвращает [IdentityKeyPair] с plaintext
 *  приватными ключами (только в памяти процесса).
 *
 *  Миграция PQ (этап B): если у загруженной записи PQ-поля пусты (старый
 *  keypair до этапа B), генерируются ML-KEM/ML-DSA пары и запись
 *  перезаписывается, СОХРАНЯЯ классические ключи (X25519/Ed25519) — полная
 *  регенерация сломала бы расшифровку старых DM. */
private fun loadOrCreateIdentityKeyPair(store: IdentityStore): IdentityKeyPair {
    val keystoreKey = getOrCreateKeystoreSecretKey()
    store.loadIdentities()?.let { blobs ->
        val secret = keystoreDecrypt(keystoreKey, blobs.secretBlob)
        val signing = keystoreDecrypt(keystoreKey, blobs.secretSigningBlob)
        // PQ-миграция: если PQ-поля пусты — старый keypair (до этапа B).
        if (blobs.publicKemKey.isEmpty() || blobs.publicSigningKeyPq.isEmpty()) {
            // Генерируем PQ-пары, сохраняем классические ключи без изменений.
            val kem = generateMlKemKeypair()
            val dsa = generateMlDsaKeypair()
            store.saveIdentities(
                IdentityBlobs(
                    secretBlob = blobs.secretBlob,
                    publicKey = blobs.publicKey,
                    secretSigningBlob = blobs.secretSigningBlob,
                    publicSigningKey = blobs.publicSigningKey,
                    secretKemBlob = keystoreEncrypt(keystoreKey, kem.secretSeed),
                    publicKemKey = kem.publicKey,
                    secretSigningPqBlob = keystoreEncrypt(keystoreKey, dsa.secretSeed),
                    publicSigningKeyPq = dsa.publicKey,
                )
            )
            return IdentityKeyPair(
                secretKey = secret,
                publicKey = blobs.publicKey,
                secretSigningKey = signing,
                publicSigningKey = blobs.publicSigningKey,
                secretKemSeed = kem.secretSeed,
                publicKemKey = kem.publicKey,
                secretSigningKeyPq = dsa.secretSeed,
                publicSigningKeyPq = dsa.publicKey,
            )
        }
        // PQ-поля заполнены — загружаем все 8 полей.
        val kemSecret = keystoreDecrypt(keystoreKey, blobs.secretKemBlob)
        val dsaSecret = keystoreDecrypt(keystoreKey, blobs.secretSigningPqBlob)
        return IdentityKeyPair(
            secretKey = secret,
            publicKey = blobs.publicKey,
            secretSigningKey = signing,
            publicSigningKey = blobs.publicSigningKey,
            secretKemSeed = kemSecret,
            publicKemKey = blobs.publicKemKey,
            secretSigningKeyPq = dsaSecret,
            publicSigningKeyPq = blobs.publicSigningKeyPq,
        )
    }
    // Генерируем новый keypair и сохраняем зашифрованным.
    val kp = generateIdentityKeypair()
    store.saveIdentities(
        IdentityBlobs(
            secretBlob = keystoreEncrypt(keystoreKey, kp.secretKey),
            publicKey = kp.publicKey,
            secretSigningBlob = keystoreEncrypt(keystoreKey, kp.secretSigningKey),
            publicSigningKey = kp.publicSigningKey,
            secretKemBlob = keystoreEncrypt(keystoreKey, kp.secretKemSeed),
            publicKemKey = kp.publicKemKey,
            secretSigningPqBlob = keystoreEncrypt(keystoreKey, kp.secretSigningKeyPq),
            publicSigningKeyPq = kp.publicSigningKeyPq,
        )
    )
    return kp
}
