package git.s00d.widgets

import git.s00d.widgets.wear.SecretsWire
import git.s00d.widgets.wear.WearWire
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Secrets travel to the watch only when opted in, only the referenced ones, never in an item (ADR 0014 §6.3). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryWearSecrets {
    private val a = "group.e2e.a"
    private val config = """{"version":1,"small":{"type":"text","content":"x"},"source":{"url":"https://api.example.com/w","headers":{"Authorization":"Bearer {{secret.API_KEY}}"}}}"""
    private val other = """{"version":1,"source":{"url":"https://other.example.com/t","headers":{"X":"{{secret.OTHER}}"}}}"""
    private val secretValue = "s3cr3t-value-7f"

    private fun rig(vararg watches: String = arrayOf("w1")): WearRig {
        val rig = WearRig(*watches)
        rig.phoneSecrets.hostList += "api.example.com"
        rig.phoneSecrets.values[a to "API_KEY"] = secretValue
        rig.phoneSecrets.values[a to "OTHER"] = "other-value"
        rig.phoneSecrets.values[a to "UNUSED"] = "unused-value"
        rig.phoneSecrets.revs[a] = "r-1"
        return rig
    }

    /** Given the opt-in and a secrets revision, when the watch sees it, then it pulls once and stores only the names a listed host gets; the values never appear in any item or log line. */
    @Test
    fun pulledOnRevision() {
        val rig = rig()
        rig.write(a, "config:w" to config, "config:o" to other)
        rig.settle()
        val s = rig.watchSecrets.getValue("w1")
        assertEquals(mapOf("API_KEY" to secretValue), s.values[a])
        assertEquals(listOf("api.example.com"), s.hosts(a))
        assertEquals(1, rig.net.requests.count { it.second == WearWire.PATH_SECRETS })
        assertTrue(rig.logs.any { it == "w1: secrets stored group=$a rev=${SecretsWire.rev("r-1", setOf("API_KEY"), listOf("api.example.com"))} names=1" })
        rig.phone.mirror(); rig.watch().start(); rig.settle()
        assertEquals("same revision: no second pull", 1, rig.net.requests.count { it.second == WearWire.PATH_SECRETS })
        for (v in listOf(secretValue, "other-value", "unused-value")) {
            assertFalse(rig.net.everPut.any { it.contains(v) })
            assertFalse(rig.logs.any { it.contains(v) })
        }
        // A new revision (a secret changed): pulled again.
        rig.phoneSecrets.values[a to "API_KEY"] = "rotated"
        rig.phoneSecrets.revs[a] = "r-2"
        rig.phone.mirror(); rig.settle()
        assertEquals("rotated", s.get(a, "API_KEY"))
        assertEquals("the first pull and the rotation refetch the sources naming it",
            listOf(a to setOf("API_KEY"), a to setOf("API_KEY")), rig.surfaces.getValue("w1").secretsChanged)
    }

    /**
     * Given the secrets pulled while no config named one (found by wear-e2e S12: the app stored
     * the secret before writing the config), when a config naming it is written, then the
     * revision moves with the names a listed host gets and the watch pulls the value.
     */
    @Test
    fun configNamingASecretLaterIsPulled() {
        val rig = rig()
        rig.write(a, "config:o" to other)
        rig.settle()
        assertEquals(emptyMap<String, String>(), rig.watchSecrets.getValue("w1").values[a].orEmpty())
        rig.write(a, "config:w" to config)
        rig.settle()
        assertEquals(mapOf("API_KEY" to secretValue), rig.watchSecrets.getValue("w1").values[a])
        assertEquals(2, rig.net.requests.count { it.second == WearWire.PATH_SECRETS })
    }

    /** Given a request for a group whose configs reference no secret for a listed host, when answered, then it is empty. */
    @Test
    fun unreferencedNamesAreNotAnswered() {
        val rig = rig()
        rig.phoneSecrets.hostList.clear()
        rig.write(a, "config:w" to config)
        rig.settle()
        assertEquals(emptyMap<String, String>(), rig.watchSecrets.getValue("w1").values[a])
    }

    /** Given the opt-in off, when mirrored, then no revision is sent, nothing is pulled, and secrets the watch had are deleted. */
    @Test
    fun optOutDeletes() {
        val rig = rig()
        rig.write(a, "config:w" to config)
        rig.settle()
        assertEquals(secretValue, rig.watchSecrets.getValue("w1").get(a, "API_KEY"))
        rig.phoneSecrets.on = false
        rig.phone.mirror(); rig.settle()
        assertNull(WearWire.storedExtras(rig.store("w1", a)).secretsRev)
        assertNull(rig.watchSecrets.getValue("w1").values[a])
        assertTrue(rig.logs.any { it == "w1: secrets deleted group=$a (the phone sends none)" })
    }

    /** Given the phone unreachable for requests, when the revision arrives, then the pull waits and runs at the next capability change. */
    @Test
    fun retryOnCapabilityChange() {
        val rig = rig()
        rig.net.dropNext("request")
        rig.write(a, "config:w" to config)
        rig.settle()
        assertNull(rig.watchSecrets.getValue("w1").values[a])
        assertTrue(rig.logs.any { it == "w1: secrets pull pending group=$a (no reachable phone)" })
        rig.net.disconnect("phone"); rig.net.connect("phone")
        rig.settle()
        assertEquals(secretValue, rig.watchSecrets.getValue("w1").get(a, "API_KEY"))
    }

    /** Given stored secrets, when the phone store is reset (new epoch), then the watch wipes them and pulls the new set. */
    @Test
    fun epochChangeWipes() {
        val rig = rig()
        rig.write(a, "config:w" to config)
        rig.settle()
        rig.prefs("phone", a).edit().clear().commit()
        rig.phoneSecrets.values.clear()
        rig.write(a, "config:w" to config)
        rig.settle()
        assertTrue(rig.logs.any { it == "w1: epoch changed group=$a: secrets cleared" })
        assertEquals(emptyMap<String, String>(), rig.watchSecrets.getValue("w1").values[a])
    }
}
