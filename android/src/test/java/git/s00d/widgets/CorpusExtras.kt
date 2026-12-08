package git.s00d.widgets

import git.s00d.widgets.wear.Blobs
import git.s00d.widgets.wear.ExtrasWire
import git.s00d.widgets.wear.SecretsWire
import git.s00d.widgets.wear.WearWire
import git.s00d.widgets.wear.WireJson
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** `tests/fixtures/watch/extras.json` (ADR 0014 §3.1): the additive context fields both ways. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusExtras {
    private val f = watchFixture("extras")
    private val g = f.getString("group")
    private val store = storeMap(f.getJSONObject("phoneStore"))

    private fun fetched(): Map<String, SourceFetch.Cached> {
        val o = f.getJSONObject("fetched")
        return o.keys().asSequence().associateWith { k ->
            val e = o.getJSONObject(k)
            SourceFetch.Cached(e.opt("data").takeIf { it != JSONObject.NULL }, WireJson.seq(e.opt("ts")), WireJson.seq(e.opt("failedAt")))
        }
    }

    private fun blobOf(ref: String): String? = f.getJSONObject("blobShas").opt(ref) as? String

    /** Given the phone's group store, source cache, blob shas, secrets revision and activities, when the context is built, then it is the fixture's; the refs without bytes yet are left out. */
    @Test
    fun phoneContextExtras() {
        val asked = mutableListOf<String>()
        val extras = ExtrasWire.build(store, fetched(), { asked += it; blobOf(it) }, f.getString("secretsRev"))
        val ctx = WearWire.context(mapOf(g to store), mapOf(g to extras), f.getJSONObject("activities"))
        assertEquals(canon(f.getJSONObject("context")), canon(ctx))
        assertTrue(WireJson.list(f.getJSONArray("noBytesYet")).all { it in asked })
    }

    /** Given the same store, when the context is built with and without extras, then every ADR 0013 field is byte for byte the same (a 0013 watch reads it unchanged). */
    @Test
    fun the0013FieldsAreUnchanged() {
        val extras = ExtrasWire.build(store, fetched(), ::blobOf, f.getString("secretsRev"))
        val plain = WearWire.context(mapOf(g to store))
        assertEquals(canon(f.getJSONObject("context0013")), canon(plain))
        val with = WearWire.context(mapOf(g to store), mapOf(g to extras), f.getJSONObject("activities"))
        val entry = with.getJSONObject("groups").getJSONObject(g)
        for (k in listOf("blobs", "fetchedTs", "secretsRev")) entry.remove(k)
        with.remove("activities")
        assertEquals(WireJson.text(plain), WireJson.text(with))
        assertTrue(ExtrasWire.build(store, emptyMap(), { null }, null).isEmpty)
    }

    /** Given the context on the watch, when its extras are read, then the blobs to fetch are the referenced shas it lacks and secrets are pulled only for a revision it has not stored. */
    @Test
    fun watchWantedAndSecrets() {
        val extras = ExtrasWire.read(f.getJSONObject("context").getJSONObject("groups").getJSONObject(g))
        val have = WireJson.list(f.getJSONArray("watchHave")).toSet()
        assertEquals(WireJson.list(f.getJSONArray("wanted")), ExtrasWire.wanted(extras) { it in have })
        val cases = f.getJSONArray("secretsPull")
        for (i in 0 until cases.length()) {
            val c = cases.getJSONObject(i)
            val stored = c.opt("storedRev") as? String
            assertEquals("storedRev=$stored", c.getBoolean("pull"), ExtrasWire.needsSecrets(extras, stored))
        }
        assertFalse(ExtrasWire.needsSecrets(ExtrasWire.read(JSONObject()), "r-1"))
    }

    /** Given malformed extras (a non-hex sha, a negative ts, an empty rev), when read, then they are skipped. */
    @Test
    fun malformedExtrasAreSkipped() {
        val e = ExtrasWire.read(JSONObject("""{"blobs":{"a":"xyz","b":"${"a".repeat(64)}"},"fetchedTs":{"w":-1,"v":5},"secretsRev":""}"""))
        assertEquals(mapOf("b" to "a".repeat(64)), e.blobs)
        assertEquals(mapOf("v" to 5L), e.fetchedTs)
        assertNull(e.secretsRev)
    }

    /** Given the fixture store, when the secret names are computed, then only the headers sent to a listed host count; a reply round-trips and a foreign one is refused. */
    @Test
    fun secretNames() {
        val hosts = WireJson.list(f.getJSONArray("secretHosts")).map { it as String }
        assertEquals(WireJson.list(f.getJSONArray("secretNames")).toSet(), SecretsWire.namesFor(store, hosts))
        assertEquals(emptySet<String>(), SecretsWire.namesFor(store, emptyList()))
        val wire = f.getJSONObject("secretsRevWire")
        assertEquals(wire.getString("withNames"), SecretsWire.rev(wire.getString("base"), SecretsWire.namesFor(store, hosts), hosts))
        assertEquals(wire.getString("noNames"), SecretsWire.rev(wire.getString("base"), emptySet(), emptyList()))
        assertEquals("a delisted host moves it", wire.getString("fewerHosts"), SecretsWire.rev(wire.getString("base"), setOf("API_KEY"), emptyList()))
        assertNotEquals(SecretsWire.rev("r-1", setOf("K"), listOf("a.example.com", "b.example.com")), SecretsWire.rev("r-1", setOf("K"), listOf("a.example.com")))
        assertEquals("host order does not count", SecretsWire.rev("r-1", setOf("K"), listOf("b", "a")), SecretsWire.rev("r-1", setOf("K"), listOf("a", "b")))
        val reply = SecretsWire.reply("E1", g, "r-1", hosts, mapOf("API_KEY" to "k")).toString().toByteArray()
        assertEquals(SecretsWire.Parsed("r-1", hosts, mapOf("API_KEY" to "k")), SecretsWire.parse(reply, "E1", g))
        assertNull("another epoch", SecretsWire.parse(reply, "E2", g))
        assertNull("another group", SecretsWire.parse(reply, "E1", "group.other"))
        val req = SecretsWire.parseRequest(SecretsWire.request("E1", g, "r-1"))!!
        assertEquals(SecretsWire.Request("E1", g, "r-1"), req)
        assertNull(SecretsWire.parseRequest("""{"v":1,"epoch":"E1","group":"nope","rev":"r"}""".toByteArray()))
    }

    /** Given an image ref's bytes, when hashed, then the sha is the lowercase hex SHA-256. */
    @Test
    fun sha256() {
        assertEquals("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", Blobs.sha256(ByteArray(0)))
    }
}
