package com.hive.messenger.plugin

import com.hive.messenger.core.DirectMessageStore
import com.hive.messenger.core.GroupVault
import com.hive.messenger.core.IdentityStore
import com.hive.messenger.core.MembershipLog
import com.hive.messenger.core.ModerationLedger
import com.hive.messenger.dmAddress

/**
 * Собирает host-side снимок для Roy-picker из реальных состояний хоста.
 * Возвращает только кандидатов PluginInviteDirectory; плагин этот список не
 * получает и не может расширить.
 */
class PluginInviteHostResolver(
    private val selfGroupPeerId: String,
    private val selfDmAddress: String,
    private val groupVault: GroupVault,
    private val membershipLog: MembershipLog,
    private val identityStore: IdentityStore,
    private val moderationLedger: ModerationLedger,
    private val dmStore: DirectMessageStore,
) {
    fun eligible(
        nowMs: ULong,
        personallyBlocked: Set<String>,
    ): List<PluginInviteCandidate> {
        val dmPeers = try {
            dmStore.listPeers(selfDmAddress).map { it.peerId }.toSet()
        } catch (_: Exception) {
            emptySet()
        }
        val contacts = ArrayList<PluginGroupContact>()
        val restrictedGroups = LinkedHashSet<String>()
        val groupIds = try {
            groupVault.listGroupIds()
        } catch (_: Exception) {
            emptyList()
        }
        for (groupId in groupIds) {
            try {
                val members = membershipLog.state(groupId)?.members.orEmpty()
                if (selfGroupPeerId !in members) continue
                val restricted =
                    moderationLedger.bannedUntil(groupId, selfGroupPeerId, nowMs) != null ||
                        moderationLedger.mutedUntil(groupId, selfGroupPeerId, nowMs) != null
                if (restricted) restrictedGroups += groupId
                for (member in members) {
                    if (member == selfGroupPeerId) continue
                    val keys = identityStore.getGroupPeerPublicKeys(groupId, member) ?: continue
                    val address = dmAddress(keys.x25519Public)
                    if (address.isEmpty() || address == selfDmAddress) continue
                    contacts += PluginGroupContact(groupId, address, address)
                }
            } catch (_: Exception) {
                // Повреждённая/неполная запись одной группы не расширяет список.
                continue
            }
        }
        return PluginInviteDirectory.eligible(
            selfDmAddress = selfDmAddress,
            groupContacts = contacts,
            restrictedGroups = restrictedGroups,
            dmPeers = dmPeers,
            personallyBlocked = personallyBlocked,
        )
    }
}
