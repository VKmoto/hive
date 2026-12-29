package com.hive.messenger.plugin

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PluginCapabilityPolicyTest {
    @Test
    fun effectiveIsIntersectionOfDeclaredSupportedAndUserGranted() {
        val effective = PluginCapabilityPolicy.effective(
            declared = listOf("sendPlugin", "onPluginMessage", "sendDm", "sendVote"),
            userGranted = listOf("sendPlugin", "onPluginMessage", "send", "sendVote"),
        )
        assertEquals(setOf("sendPlugin", "onPluginMessage"), effective)
        assertTrue(PluginCapabilityPolicy.allows(effective, "sendPlugin"))
        assertFalse(PluginCapabilityPolicy.allows(effective, "send"))
        assertFalse(PluginCapabilityPolicy.allows(effective, "sendDm"))
        assertFalse(PluginCapabilityPolicy.allows(effective, "sendVote"))
    }

    @Test
    fun noAutomaticGrantsAndUnknownCapabilitiesAreRejected() {
        assertTrue(PluginCapabilityPolicy.effective(listOf("send"), emptyList()).isEmpty())
        assertTrue(PluginCapabilityPolicy.sanitizeUserGrant(listOf("sendVote", "Join", "send")).let {
            it == setOf("send")
        })
        assertFalse(PluginCapabilityPolicy.allows(setOf("sendVote"), "sendVote"))
    }
}
