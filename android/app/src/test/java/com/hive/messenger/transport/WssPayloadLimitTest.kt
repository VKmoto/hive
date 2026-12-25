package com.hive.messenger.transport

import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class WssPayloadLimitTest {
    @Test
    fun relay_bounds_are_enforced_before_framing() {
        assertFalse(isRelayPayloadSizeValid(0))
        assertTrue(isRelayPayloadSizeValid(1))
        assertTrue(isRelayPayloadSizeValid(MAX_WSS_PUBLISH_PAYLOAD_BYTES))
        assertFalse(isRelayPayloadSizeValid(MAX_WSS_PUBLISH_PAYLOAD_BYTES + 1))
    }
}
