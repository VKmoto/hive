package com.hive.messenger.plugin

import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.unit.dp
import java.io.InputStream
import java.util.zip.ZipFile

private const val DND_PACKAGE = "com.hive.plugins.dnd"
private const val DND_ACTIVITY = "com.hive.plugins.dnd.MainActivity"

@Composable
fun PluginGamesDialog(context: Context, onDismiss: () -> Unit) {
    val prefs = remember { context.getSharedPreferences("roy_preferences", Context.MODE_PRIVATE) }
    val registry = remember { PluginRegistry(prefs) }
    val trusts = remember { TrustedDeveloperStore(prefs) }
    val coordinator = remember { PluginLaunchCoordinator(context, registry, trusts) }
    var entries by remember { mutableStateOf(registry.installed()) }
    var status by remember { mutableStateOf("") }
    var warningFor by remember { mutableStateOf<InstalledPlugin?>(null) }
    var refresh by remember { mutableStateOf(0) }

    fun launch(entry: InstalledPlugin, accepted: Boolean) {
        val prepared = coordinator.prepareLaunch(entry.pluginId, accepted)
        if (prepared == null) {
            if (!accepted) warningFor = entry else status = "launch_rejected"
            return
        }
        val intent = Intent().setClassName(DND_PACKAGE, DND_ACTIVITY)
            .putExtra("launch_token", prepared.launchToken)
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        try {
            context.startActivity(intent)
            status = "launched"
            warningFor = null
        } catch (_: Exception) {
            status = "plugin_not_found"
        }
    }

    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text("Игры") },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Text(if (entries.isEmpty()) "Плагины ещё не зарегистрированы" else "Установленные плагины")
                if (status.isNotEmpty()) Text(status)
                for (entry in entries) {
                    Button(onClick = { launch(entry, false) }, modifier = Modifier.fillMaxWidth()) {
                        Text("Запустить ${entry.name} ${entry.version}")
                    }
                }
                TextButton(onClick = {
                    // Минимальный тестовый импорт установленного D&D APK.
                    val result = inspectInstalledDnd(context, registry)
                    status = result
                    entries = registry.installed()
                    refresh += 1
                }) { Text("Найти установленный D&D Assistant") }
                if (refresh > 0) Text("Записей: ${entries.size}")
            }
        },
        confirmButton = { TextButton(onClick = onDismiss) { Text("Закрыть") } },
    )

    warningFor?.let { entry ->
        AlertDialog(
            onDismissRequest = { warningFor = null },
            title = { Text("Плагин стороннего разработчика") },
            text = {
                Text("Вы запускаете плагин на свой страх и риск. Запустить?")
            },
            confirmButton = { TextButton(onClick = { launch(entry, true) }) { Text("Запустить") } },
            dismissButton = { TextButton(onClick = { warningFor = null }) { Text("Отменить") } },
        )
    }
}

private fun readAsset(apkPath: String, name: String): String {
    ZipFile(apkPath).use { zip ->
        val entry = zip.getEntry(name) ?: error("missing $name")
        return zip.getInputStream(entry).bufferedReader(Charsets.UTF_8).use { it.readText() }
    }
}

private fun inspectInstalledDnd(context: Context, registry: PluginRegistry): String {
    return try {
        val info = context.packageManager.getPackageInfo(
            DND_PACKAGE,
            PackageManager.GET_SIGNING_CERTIFICATES,
        )
        val appInfo = info.applicationInfo ?: return "missing_application_info"
        val uid = appInfo.uid
        val actual = PluginPackageResolver(context).resolve(uid)?.certSha256
            ?: return "cert_unavailable"
        val host = PluginPackageResolver(context)
            .resolve(android.os.Process.myUid())?.certSha256
        val manifest = readAsset(appInfo.sourceDir, "assets/plugin.json")
        val registration = registry.verifyAndRegister(
            manifestJson = manifest,
            apkPath = appInfo.sourceDir,
            actualCertSha256 = actual,
            hostCertSha256 = host,
            confirmedFirstUse = true,
            allowKeyChange = false,
            packageName = DND_PACKAGE,
            appUid = uid,
        )
        if (registration.accepted) "registered" else "rejected:${registration.decision}"
    } catch (error: Exception) {
        "not_installed_or_invalid:${error.javaClass.simpleName}"
    }
}
