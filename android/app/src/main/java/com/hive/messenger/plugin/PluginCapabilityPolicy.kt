package com.hive.messenger.plugin

/**
 * Пересечение трёх множеств: объявлено в plugin.json, поддерживается хостом,
 * выдано пользователем. Никаких неявных возможностей. sendPlugin и
 * onPluginMessage не требуют send/sendDm — это отдельные capabilities.
 */
object PluginCapabilityPolicy {
    val HOST_SUPPORTED: Set<String> = setOf(
        "sendPlugin",
        "onPluginMessage",
        "send",
        "sendDm",
        "getHistory",
        "onMessage",
        "onPeerState",
    )

    fun effective(declared: Collection<String>, userGranted: Collection<String>): Set<String> =
        declared.toSet().intersect(userGranted.toSet()).intersect(HOST_SUPPORTED)

    fun sanitizeUserGrant(requested: Collection<String>): Set<String> =
        requested.toSet().intersect(HOST_SUPPORTED)

    fun allows(effective: Set<String>, capability: String): Boolean =
        capability in HOST_SUPPORTED && capability in effective
}
