package com.hive.messenger.ui.chat

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SenderNameEnvelopeTest {
    @Test fun unicode_name_roundtrips_inside_payload() {
        val text = "секретный текст".toByteArray()
        val wrapped = SenderNameEnvelope.wrap(text, "  Алиса  ")
        val (name, payload) = SenderNameEnvelope.unwrap(wrapped)
        assertEquals("Алиса", name)
        assertArrayEquals(text, payload)
    }

    @Test fun plain_payload_is_compatible_no_name() {
        val (name, payload) = SenderNameEnvelope.unwrap("hello".toByteArray())
        assertNull(name)
        assertArrayEquals("hello".toByteArray(), payload)
    }

    @Test fun empty_or_oversized_name_is_not_embedded() {
        val text = byteArrayOf(1, 2, 3)
        assertArrayEquals(text, SenderNameEnvelope.wrap(text, "   "))
        assertArrayEquals(text, SenderNameEnvelope.wrap(text, "я".repeat(33)))
    }
}
