package com.hive.messenger.ui.chat

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test

class PhotoPayloadTest {
    @Test
    fun caption_roundtrip_preserves_image_and_unicode() {
        val image = byteArrayOf(1, 2, 3, 4, 5)
        val packed = packPhotoPayload(image, "Летний день 🌤")
        val decoded = unpackPhotoPayload(packed)
        assertEquals("Летний день 🌤", decoded.caption)
        assertArrayEquals(image, decoded.image)
    }

    @Test
    fun empty_caption_still_uses_uniform_format() {
        val image = byteArrayOf(0x7f, 0x45, 0x4c, 0x46)
        val packed = packPhotoPayload(image, "")
        val decoded = unpackPhotoPayload(packed)
        assertEquals("", decoded.caption)
        assertArrayEquals(image, decoded.image)
        assertEquals(false, packed.contentEquals(image))
    }
}
