package com.hive.messenger.plugin

import java.security.SecureRandom
import java.util.Base64

/** Технический вызывающий: UID пакета Android и его фактический сертификат.
 *  Это не оценка добросовестности плагина. */
data class PluginCallerIdentity(
    val packageName: String,
    val uid: Int,
    val certSha256: String,
)

/** Resolver реализует PackageManager/PackageInfo.signingInfo на Android. */
fun interface PluginCallerResolver {
    fun resolve(uid: Int): PluginCallerIdentity?
}

/** true — сторонний разработчик, нужно предупреждение пользователя.
 *  Собственная подпись Roy (тот же сертификат, регистр hex не важен) —
 *  без предупреждения и без TOFU. Неизвестный/невалидный сертификат хоста
 *  трактуем консервативно как сторонний. */
fun pluginRequiresRiskWarning(
    hostCertSha256: String?,
    actualCertSha256: String,
    developerTrustedByUser: Boolean = false,
): Boolean {
    if (developerTrustedByUser) return false
    if (hostCertSha256 == null) return true
    val host = hostCertSha256.lowercase()
    val actual = actualCertSha256.lowercase()
    if (host.length != 64 || actual.length != 64) return true
    if (!host.all { it in '0'..'9' || it in 'a'..'f' }) return true
    if (!actual.all { it in '0'..'9' || it in 'a'..'f' }) return true
    return host != actual
}

data class PluginSessionPrincipal(
    val sessionToken: String,
    val pluginId: String,
    val packageName: String,
    val uid: Int,
    val certSha256: String,
)

/**
 * Одноразовые launch-токены и активные Binder-сессии плагинов.
 *
 * Токен выдаётся только после того, как пользователь установил APK и явно
 * подтвердил предупреждение о запуске стороннего кода. Никакой проверки
 * поведения/добросовестности здесь нет. При подключении требуем совпадение
 * токена, UID, имени пакета и сертификата; токен расходуется при первой
 * попытке (в том числе неуспешной), повтор не проходит. Секреты не логируются.
 * Новый запуск того же pluginId отзывает его старые токены и сессии.
 */
class PluginBindingAuth(
    private val random: SecureRandom = SecureRandom(),
    private val nowMs: () -> Long = { System.currentTimeMillis() },
) {
    private data class Lease(
        val pluginId: String,
        val packageName: String,
        val uid: Int,
        val certSha256: String,
        val expiresAtMs: Long,
    )

    private val lock = Any()
    private val leases = HashMap<String, Lease>()
    private val sessions = HashMap<String, Lease>()

    fun issueOneTimeToken(
        pluginId: String,
        packageName: String,
        uid: Int,
        pinnedCertSha256: String,
        ttlMs: Long = 30_000L,
    ): String = synchronized(lock) {
        require(pluginId.isNotBlank() && packageName.isNotBlank()) { "invalid plugin identity" }
        require(pinnedCertSha256.length == 64) { "invalid pinned certificate" }
        require(ttlMs > 0L) { "invalid token ttl" }
        val now = nowMs()
        leases.entries.removeIf { it.value.expiresAtMs < now }
        // Новый lifecycle-запуск: старые Binder-сессии и невостребованные
        // launch-токены этого плагина больше не действуют.
        leases.entries.removeIf { it.value.pluginId == pluginId }
        sessions.entries.removeIf { it.value.pluginId == pluginId }
        val token = newSecret()
        leases[token] = Lease(
            pluginId,
            packageName,
            uid,
            pinnedCertSha256.lowercase(),
            now + ttlMs,
        )
        token
    }

    /** Возвращает sessionToken или null. Любое предъявление расходует токен. */
    fun authenticateLaunch(
        token: String,
        callingUid: Int,
        resolver: PluginCallerResolver,
    ): String? {
        val lease: Lease
        val now: Long
        synchronized(lock) {
            now = nowMs()
            lease = leases.remove(token) ?: return null
        }
        if (lease.expiresAtMs < now || lease.uid != callingUid) return null
        val caller = try {
            resolver.resolve(callingUid)
        } catch (_: Exception) {
            null
        } ?: return null
        if (caller.uid != callingUid ||
            caller.packageName != lease.packageName ||
            caller.certSha256.lowercase() != lease.certSha256
        ) return null
        val sessionToken = newSecret()
        synchronized(lock) {
            sessions[sessionToken] = lease.copy(expiresAtMs = now + 30 * 60_000L)
        }
        return sessionToken
    }

    /** Проверка на каждом broker-вызове, не только при connect. */
    fun authorize(
        sessionToken: String,
        callingUid: Int,
        resolver: PluginCallerResolver,
    ): PluginSessionPrincipal? {
        val lease: Lease
        val now = nowMs()
        synchronized(lock) {
            lease = sessions[sessionToken] ?: return null
            if (lease.expiresAtMs < now) {
                sessions.remove(sessionToken)
                return null
            }
        }
        if (lease.uid != callingUid) return null
        val caller = try {
            resolver.resolve(callingUid)
        } catch (_: Exception) {
            null
        } ?: return null
        if (caller.uid != callingUid ||
            caller.packageName != lease.packageName ||
            caller.certSha256.lowercase() != lease.certSha256
        ) return null
        return PluginSessionPrincipal(
            sessionToken,
            lease.pluginId,
            lease.packageName,
            lease.uid,
            lease.certSha256,
        )
    }

    fun revoke(sessionToken: String) {
        synchronized(lock) { sessions.remove(sessionToken) }
    }

    fun revokeUid(uid: Int) {
        synchronized(lock) {
            sessions.entries.removeIf { it.value.uid == uid }
            leases.entries.removeIf { it.value.uid == uid }
        }
    }

    /** Отзыв при смерти/остановке конкретного плагина. */
    fun revokePlugin(pluginId: String) {
        synchronized(lock) {
            sessions.entries.removeIf { it.value.pluginId == pluginId }
            leases.entries.removeIf { it.value.pluginId == pluginId }
        }
    }

    private fun newSecret(): String {
        val bytes = ByteArray(32)
        random.nextBytes(bytes)
        return Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
    }
}
