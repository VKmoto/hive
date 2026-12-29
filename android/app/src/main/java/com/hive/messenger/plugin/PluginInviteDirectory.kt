package com.hive.messenger.plugin

import com.hive.messenger.core.PluginContactEligibility
import com.hive.messenger.core.PluginInviteBasis
import com.hive.messenger.core.pluginInviteBases

/** Участник активной группы, уже разрешённый хостом в DM-адрес. */
data class PluginGroupContact(
    val groupId: String,
    val dmAddress: String,
    val label: String,
)

data class PluginInviteCandidate(
    val dmAddress: String,
    val label: String,
    val basis: List<PluginInviteBasis>,
)

/**
 * Host-side фильтр для picker приглашений. Возвращает только адреса,
 * с которыми есть действующая общая группа без санкции Алисы или реальная
 * DM-история; личный DM-бан исключает человека полностью. Плагин не получает
 * этот список и не может запросить кого-то вне результата picker.
 */
object PluginInviteDirectory {
    fun eligible(
        selfDmAddress: String,
        groupContacts: List<PluginGroupContact>,
        restrictedGroups: Set<String>,
        dmPeers: Set<String>,
        personallyBlocked: Set<String>,
    ): List<PluginInviteCandidate> {
        val contactsByDm = groupContacts
            .filter { it.dmAddress.isNotEmpty() && it.dmAddress != selfDmAddress }
            .groupBy { it.dmAddress }
        val addresses = (contactsByDm.keys + dmPeers)
            .filter { it.isNotEmpty() && it != selfDmAddress }
            .toSortedSet()
        val restricted = restrictedGroups.toList().sorted()
        return addresses.mapNotNull { address ->
            val contacts = contactsByDm[address].orEmpty()
            val sharedGroups = contacts.map { it.groupId }.distinct().sorted()
            val eligibility = PluginContactEligibility(
                peerId = address,
                sharedGroups = sharedGroups,
                restrictedSharedGroups = restricted,
                hasDmHistory = address in dmPeers,
                dmPersonallyBlocked = address in personallyBlocked,
            )
            val basis = pluginInviteBases(eligibility)
            if (basis.isEmpty()) {
                null
            } else {
                val label = contacts.firstOrNull { it.label.isNotBlank() }?.label ?: address
                PluginInviteCandidate(address, label, basis)
            }
        }
    }
}
