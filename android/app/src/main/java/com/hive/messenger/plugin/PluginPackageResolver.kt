package com.hive.messenger.plugin

import android.content.Context
import android.content.pm.PackageManager
import android.os.Build
import java.security.MessageDigest

/** Возвращает SHA-256 DER-сертификата в нижнем hex. Чистая функция для тестов. */
fun pluginCertificateSha256(certificateDer: ByteArray): String =
    MessageDigest.getInstance("SHA-256")
        .digest(certificateDer)
        .joinToString("") { byte -> "%02x".format(byte) }

/**
 * PackageManager-resolver для PluginBindingAuth. Проверяет только фактическую
 * техническую личность вызывающего UID; добросовестность плагина не оценивает.
 * Общий UID нескольких пакетов или несколько подписантов => отказ.
 */
class PluginPackageResolver(context: Context) : PluginCallerResolver {
    private val packageManager = context.applicationContext.packageManager

    @Suppress("DEPRECATION")
    override fun resolve(uid: Int): PluginCallerIdentity? {
        if (uid < 0) return null
        return try {
            val packages = packageManager.getPackagesForUid(uid) ?: return null
            if (packages.size != 1) return null
            val packageName = packages.single()
            val flags = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                PackageManager.GET_SIGNING_CERTIFICATES
            } else {
                PackageManager.GET_SIGNATURES
            }
            val info = packageManager.getPackageInfo(packageName, flags)
            val signatures = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.P) {
                val signing = info.signingInfo ?: return null
                if (signing.hasMultipleSigners()) return null
                signing.apkContentsSigners ?: return null
            } else {
                info.signatures ?: return null
            }
            if (signatures.size != 1) return null
            val applicationInfo = info.applicationInfo ?: return null
            if (applicationInfo.uid != uid) return null
            PluginCallerIdentity(
                packageName = packageName,
                uid = uid,
                certSha256 = pluginCertificateSha256(signatures.single().toByteArray()),
            )
        } catch (_: PackageManager.NameNotFoundException) {
            null
        } catch (_: Exception) {
            null
        }
    }
}
