package com.hive.messenger.plugin

import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class PluginBindingAuthTest {
    private val cert = "ab".repeat(32)
    private val identity = PluginCallerIdentity("com.example.chess", 10123, cert)
    private val resolver = PluginCallerResolver { uid ->
        if (uid == identity.uid) identity else null
    }

    @Test
    fun hostSignedPluginsNeedNoRiskWarningButThirdPartyDo() {
        assertFalse(pluginRequiresRiskWarning(cert, cert.uppercase()))
        assertTrue(pluginRequiresRiskWarning("cd".repeat(32), cert))
        assertTrue(pluginRequiresRiskWarning(null, cert))
        assertTrue(pluginRequiresRiskWarning("not-a-cert", cert))
        assertFalse(pluginRequiresRiskWarning("cd".repeat(32), cert, developerTrustedByUser = true))
    }

    @Test
    fun tokenRequiresSameUidPackageCertificateAndIsSingleUse() {
        val auth = PluginBindingAuth(nowMs = { 1000L })
        val token = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert)
        val first = auth.authenticateLaunch(token, identity.uid, resolver)
        assertNotNull(first)
        assertNull(auth.authenticateLaunch(token, identity.uid, resolver))

        val wrongCert = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, "cd".repeat(32))
        assertNull(auth.authenticateLaunch(wrongCert, identity.uid, resolver))
        val wrongUid = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert)
        assertNull(auth.authenticateLaunch(wrongUid, identity.uid + 1, resolver))
    }

    @Test
    fun expiredTokenAndRevokedSessionAreRejected() {
        var now = 1000L
        val auth = PluginBindingAuth(nowMs = { now })
        val expired = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert, 100L)
        now += 101L
        assertNull(auth.authenticateLaunch(expired, identity.uid, resolver))

        val token = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert)
        val session = auth.authenticateLaunch(token, identity.uid, resolver)!!
        assertNotNull(auth.authorize(session, identity.uid, resolver))
        auth.revoke(session)
        assertNull(auth.authorize(session, identity.uid, resolver))
    }

    @Test
    fun sessionsAreDistinctAndOnlySameCallerAuthorizes() {
        val auth = PluginBindingAuth(nowMs = { 2000L })
        val one = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert)
        val two = auth.issueOneTimeToken("com.example.other", identity.packageName, identity.uid, cert)
        assertNotEquals(one, two)
        val session = auth.authenticateLaunch(one, identity.uid, resolver)!!
        assertNull(auth.authorize(session, identity.uid + 1, resolver))
        val principal = auth.authorize(session, identity.uid, resolver)
        assertEquals("com.example.chess", principal?.pluginId)
        auth.revokeUid(identity.uid)
        assertNull(auth.authorize(session, identity.uid, resolver))
        assertNull(auth.authenticateLaunch(two, identity.uid, resolver))
    }

    @Test
    fun newLaunchInvalidatesPreviousTokenAndSession() {
        val auth = PluginBindingAuth(nowMs = { 2000L })
        val oldToken = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert)
        val oldSession = auth.authenticateLaunch(oldToken, identity.uid, resolver)!!
        val pending = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert)
        assertNull(auth.authorize(oldSession, identity.uid, resolver))
        val currentSession = auth.authenticateLaunch(pending, identity.uid, resolver)!!
        assertNull(auth.authorize(oldSession, identity.uid, resolver))

        val stale = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert)
        val fresh = auth.issueOneTimeToken("com.example.chess", identity.packageName, identity.uid, cert)
        assertNull(auth.authenticateLaunch(stale, identity.uid, resolver))
        assertNull(auth.authorize(currentSession, identity.uid, resolver))
        val live = auth.authenticateLaunch(fresh, identity.uid, resolver)!!
        auth.revokePlugin("com.example.chess")
        assertNull(auth.authorize(live, identity.uid, resolver))
    }
}
