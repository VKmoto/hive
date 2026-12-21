package com.hive.messenger

import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import com.hive.messenger.ui.theme.RoyTheme
import com.hive.messenger.core.Dedup
import com.hive.messenger.core.Group
import com.hive.messenger.core.Message
import com.hive.messenger.core.MessageType
import com.hive.messenger.core.Outbox
import com.hive.messenger.core.Priority
import com.hive.messenger.core.QueueLimits
import com.hive.messenger.core.Route
import com.hive.messenger.core.TransportAvailability
import com.hive.messenger.core.decodeMessage
import com.hive.messenger.core.encodeMessage
import com.hive.messenger.core.createInvite
import com.hive.messenger.core.generateInviteQr
import com.hive.messenger.core.QrMatrix
import com.hive.messenger.core.route
import com.hive.messenger.transport.BleFraming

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
            RoyTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    RoyHome()
                }
            }
        }
    }
}

@Composable
fun RoyHome() {
    val smokeTestResult = remember {
        try {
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
            )
            val route = route(message, availability)

            // Group: join with password, check epoch
            val group = Group("group-1", "secret")
            group.join("alice", "secret")
            val rotation = group.rotate()

            // Invite: create and generate QR
            val invite = createInvite("group-1", group.epoch())
            val qrPng = try {
                val qrMatrix = generateInviteQr(invite)
                "QR OK: ${qrMatrix.width}x${qrMatrix.width}"
            } catch (e: Exception) {
                "QR ERROR: ${e.message}"
            }

            // Dedup: insert idempotent
            val dedup = Dedup()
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
                "dedup=$isNew1/$isDup, wire=$wireOk, $qrPng"
        } catch (e: Exception) {
            "Core ERROR: ${e.message}"
        }
    }

    Column(
        modifier = Modifier.fillMaxSize(),
        horizontalAlignment = Alignment.CenterHorizontally,
        verticalArrangement = Arrangement.Center,
    ) {
        Text(
            text = stringResource(R.string.app_name),
            style = MaterialTheme.typography.headlineMedium,
        )
        Text(
            text = stringResource(R.string.home_subtitle),
            style = MaterialTheme.typography.bodyMedium,
        )
        Text(
            text = smokeTestResult,
            style = MaterialTheme.typography.bodySmall,
            modifier = Modifier.padding(top = 16.dp),
        )
    }
}
