package com.hive.messenger.diagnostics

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DiagnosticsLogTest {
    @Test
    fun `mac addresses are redacted and newlines do not forge entries`() {
        DiagnosticsLog.clear()
        DiagnosticsLog.add("I", "Test", "peer aa:bb:cc:dd:ee:ff\nforged line")
        val text = DiagnosticsLog.snapshot()
        assertTrue(text.contains("<mac>"))
        assertFalse(text.contains("aa:bb:cc:dd:ee:ff", ignoreCase = true))
        assertEquals(1, text.lines().size)
    }

    @Test
    fun `ring keeps only newest 800 entries`() {
        DiagnosticsLog.clear()
        for (index in 1..805) DiagnosticsLog.add("D", "Ring", "entry-$index")
        val lines = DiagnosticsLog.snapshot().lines()
        assertEquals(800, lines.size)
        assertTrue(lines.first().endsWith("entry-6"))
        assertTrue(lines.last().endsWith("entry-805"))
    }

    @Test
    fun `clear removes previous events`() {
        DiagnosticsLog.add("W", "Test", "before-clear")
        DiagnosticsLog.clear()
        assertEquals("", DiagnosticsLog.snapshot())
    }
}
