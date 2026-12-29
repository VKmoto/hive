package com.hive.messenger.plugin

import org.junit.Assert.assertEquals
import org.junit.Test

class PluginCertificateFingerprintTest {
    @Test
    fun sha256FingerprintIsLowercaseHex() {
        assertEquals(
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            pluginCertificateSha256("abc".toByteArray()),
        )
    }
}
