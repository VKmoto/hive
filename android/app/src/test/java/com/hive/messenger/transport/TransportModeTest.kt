package com.hive.messenger.transport

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class TransportModeTest {
    @Test
    fun auto_preserves_all_real_availability() {
        const val ble = true
        const val wifi = true
        const val wss = true
        assertEquals(
            EffectiveTransportAvailability(ble, wifi, wss),
            TransportMode.AUTO.effectiveAvailability(ble, wifi, wss),
        )
    }

    @Test
    fun mesh_never_routes_to_internet_but_keeps_mesh_when_available() {
        val effective = TransportMode.MESH.effectiveAvailability(
            ble = true,
            wifiDirect = false,
            internetWss = true,
        )
        assertTrue(effective.ble)
        assertFalse(effective.wifiDirect)
        assertFalse(effective.internetWss)
        assertEquals(
            EffectiveTransportAvailability(ble = false, wifiDirect = false, internetWss = false),
            TransportMode.MESH.effectiveAvailability(
                ble = false,
                wifiDirect = false,
                internetWss = true,
            ),
        )
    }

    @Test
    fun internet_never_falls_back_to_mesh() {
        val effective = TransportMode.INTERNET.effectiveAvailability(
            ble = true,
            wifiDirect = true,
            internetWss = true,
        )
        assertFalse(effective.ble)
        assertFalse(effective.wifiDirect)
        assertTrue(effective.internetWss)
        assertFalse(
            TransportMode.INTERNET.effectiveAvailability(
                ble = true,
                wifiDirect = true,
                internetWss = false,
            ).internetWss,
        )
    }

    @Test
    fun live_status_requires_at_least_one_real_transport() {
        assertTrue(TransportStatus(meshAvailable = true, internetAvailable = false).anyAvailable)
        assertTrue(TransportStatus(meshAvailable = false, internetAvailable = true).anyAvailable)
        assertFalse(TransportStatus(meshAvailable = false, internetAvailable = false).anyAvailable)
    }
}
