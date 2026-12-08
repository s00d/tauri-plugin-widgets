package git.s00d.widgets

import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.WearWire
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** The Wear OS mirror end to end over the fake Data Layer (ADR 0014 §2–§3). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryWearMirror {
    private val a = "group.e2e.a"
    private val b = "group.e2e.b"
    private val c = "group.e2e.c"
    private val toggleConfig = """{"version":1,"small":{"type":"text","content":"{{state.on}}"},"state":{"on":false}}"""

    private fun state(rig: WearRig, node: String, g: String, w: String = "w"): Any? =
        (WidgetStoreKeys.readState({ rig.store(node, g)[it] }, w, null, JSONObject(toggleConfig).opt("state")) as JSONObject).opt("on")

    /** Given three groups (one only written after start, one with no config), when the phone mirrors, then the watch holds every group's mirrored keys and nothing else of the phone store. */
    @Test
    fun everyGroupIsMirrored() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig, "pending_actions" to "[]", "push-token-endpoint" to "x")
        rig.write(c, "data:only" to """{"x":1}""")
        rig.phone.start(); rig.watch().start()
        rig.settle()
        rig.write(b, "config:z" to """{"version":1}""")
        rig.settle()
        assertEquals(listOf(a, b, c), rig.watch().groups())
        assertEquals(toggleConfig, rig.mirrored("w1", a, "config:w"))
        assertNull(rig.mirrored("w1", a, "pending_actions"))
        assertNull(rig.mirrored("w1", a, "push-token-endpoint"))
        assertEquals("""{"version":1}""", rig.mirrored("w1", b, "config:z"))
        assertEquals("""{"x":1}""", rig.mirrored("w1", c, "data:only"))
        assertEquals(listOf("$a|w", "$b|z"), rig.watch().placements().map { it.key() })
        assertTrue(rig.surfaces.getValue("w1").redraws.flatten().containsAll(listOf(a, b, c)))
    }

    /** Given a mirrored toggle, when the watch taps it with the phone reachable, then the request path applies it once, the watch shows it at once and keeps it after the ack (the toggle never flips back), and the app is told. */
    @Test
    fun tapViaRequest() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        assertEquals(true, state(rig, "w1", a))
        rig.settle()
        val q = rig.pending(a)
        assertEquals(1, q.size)
        assertEquals(WidgetStoreKeys.TAP_ACTION, q[0].getString("action"))
        assertEquals(a, q[0].getString("group"))
        assertEquals(listOf(a), rig.notified)
        assertTrue(rig.net.requests.any { it.second == WearWire.PATH_OUTBOX })
        assertEquals(true, state(rig, "w1", a))
        // The app applies it later and writes the state: the watch follows, still true.
        rig.write(a, "state:w" to """{"on":true}""", "pending_actions" to "[]")
        rig.settle()
        assertEquals(true, state(rig, "w1", a))
        assertEquals(0, rig.watch().status().getInt("pending"))
        assertEquals(1, WearWire.applied(rig.store("phone", a)).values.single())
    }

    /** Given the phone unreachable for requests, when the watch taps, then the outbox item carries it once the link is back: applied once, acked, nothing applied twice on a redelivery. */
    @Test
    fun tapViaItemWithPhoneUnreachable() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.net.dropNext("request")
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        rig.settle()
        assertEquals(1, rig.pending(a).size)
        assertTrue(rig.logs.any { it.contains("applied=true via=item") })
        rig.phone.receive(rig.net.items("phone").filter { it.path == WearWire.PATH_OUTBOX })
        rig.settle()
        assertEquals("a redelivered outbox applies nothing", 1, rig.pending(a).size)
        assertEquals(0, rig.watch().status().getInt("pending"))
    }

    /** Given two watches, when w1 taps, then each has its own outbox id acked separately, and w2 shows the tap once the phone applied it. */
    @Test
    fun twoWatches() {
        val rig = WearRig("w1", "w2")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        rig.settle()
        rig.tap("w2", Placement(a, "w", null), JSONObject().put("action", "refresh"))
        rig.settle()
        val applied = WearWire.applied(rig.store("phone", a))
        assertEquals(2, applied.size)
        assertTrue(applied.keys.any { it.startsWith("w1-") } && applied.keys.any { it.startsWith("w2-") })
        rig.write(a, "state:w" to """{"on":true}""")
        rig.settle()
        assertEquals(true, state(rig, "w2", a))
        assertEquals(2, rig.pending(a).size)
    }

    /** Given a killed phone process, when a new PhoneMirror starts from the persisted prefs, then it applies the waiting outbox item and the watch catches up. */
    @Test
    fun phoneKilled() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.net.dropNext("request")
        rig.net.disconnect("phone")
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        rig.settle()
        rig.newPhone()
        rig.net.connect("phone")
        rig.phone.start()
        rig.settle()
        assertEquals(1, rig.pending(a).size)
        assertEquals(0, rig.watch().status().getInt("pending"))
        assertEquals(true, state(rig, "w1", a))
    }

    /** Given a killed watch process, when a new WatchMirror starts, then it applies the mirror item it already has and flushes its outbox. */
    @Test
    fun watchKilled() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.net.disconnect("phone")
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        rig.execs.getValue("w1").drain()
        rig.newWatch("w1")
        rig.net.connect("phone")
        rig.watch().start()
        rig.settle()
        assertEquals(1, rig.pending(a).size)
        assertEquals(true, state(rig, "w1", a))
    }

    /** Given the watch offline, when it taps twice and reconnects, then each tap is applied exactly once. */
    @Test
    fun offlineTwoTaps() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.net.disconnect("w1")
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        rig.tap("w1", Placement(a, "w", null), JSONObject().put("action", "next"))
        rig.settle()
        assertEquals(0, rig.pending(a).size)
        assertEquals(2, rig.watch().status().getInt("pending"))
        rig.net.connect("w1")
        rig.settle()
        assertEquals(2, rig.pending(a).size)
        assertEquals(0, rig.watch().status().getInt("pending"))
    }

    /** Given a tap the phone applied but never acked, when the phone store is reset (new epoch), then nothing is applied twice; the watch drops it (counted) and syncs with the new epoch. */
    @Test
    fun resetStore() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.net.dropNext("request")
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        rig.execs.getValue("w1").drain()
        rig.net.deliver() // the outbox item reaches the phone
        rig.phoneExec.drain()
        assertEquals(1, rig.pending(a).size)
        rig.net.dropNext("data") // the phone's ack context is lost
        rig.settle()
        assertEquals(1, rig.watch().status().getInt("pending"))
        // Wipe: a new epoch, nothing applied.
        rig.prefs("phone", a).edit().clear().commit()
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        assertEquals(0, rig.pending(a).size)
        val s = rig.watch().status()
        assertEquals(0, s.getInt("pending"))
        assertEquals(1, s.getInt("dropped"))
        assertEquals(rig.epoch(a), rig.store("w1", a)[WearWire.MIRROR_EPOCH])
    }

    /** Given a context over 90 KiB, when mirrored, then it goes as an Asset and the watch applies it; over 1 MiB the phone reports payloadTooLarge and sends nothing. */
    @Test
    fun largeContexts() {
        val rig = WearRig("w1")
        // Values travel deflated (ADR 0015): random letters keep ~80 % of their size, repeats would not.
        fun noise(n: Int, seed: Long) = java.util.Random(seed).let { r -> String(CharArray(n) { 'a' + r.nextInt(26) }) }
        val big = noise(150 * 1024, 1)
        rig.write(a, "data:w" to JSONObject().put("t", big).toString())
        rig.settle()
        val item = rig.net.items("phone").single { it.path == WearWire.PATH_MIRROR }
        assertNull(item.bytes)
        assertNotNull(item.assets["ca"])
        assertEquals(big, JSONObject(rig.mirrored("w1", a, "data:w")!!).getString("t"))

        rig.write(a, "data:w" to JSONObject().put("t", noise(1600 * 1024, 2)).toString())
        rig.settle()
        assertEquals("payloadTooLarge", rig.phone.status().getString("lastError"))
        assertEquals(big, JSONObject(rig.mirrored("w1", a, "data:w")!!).getString("t"))
    }

    /** Given a duplicate delivery of the mirror item, when applied twice, then the store is written once. */
    @Test
    fun duplicateDelivery() {
        val rig = WearRig("w1")
        rig.net.duplicateNext("data")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        assertEquals(toggleConfig, rig.mirrored("w1", a, "config:w"))
        assertEquals(1, rig.logs.count { it.startsWith("w1: context applied group=$a mirrored=true") })
    }

    /** Given a synced watch whose outbox item is already put, when the phone forces a resend (`resent`), then the watch puts its outbox again, stamped: an equal put would reach nothing (watch-e2e step 7: `wcd` sent no equal context either). */
    @Test
    fun forcedResendPutsADifferentOutbox() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        val before = rig.net.items("w1").single { it.path == WearWire.PATH_OUTBOX }
        val mirror = rig.net.items("phone").single { it.path == WearWire.PATH_MIRROR }
        rig.phoneLink.put(WearWire.PATH_MIRROR, JSONObject(String(mirror.bytes!!)).put("resent", rig.clock.now()).toString().toByteArray(), emptyMap())
        rig.settle()
        val after = rig.net.items("w1").single { it.path == WearWire.PATH_OUTBOX }
        assertFalse("the resend is a new item", before == after)
        assertEquals(rig.clock.now(), JSONObject(String(after.bytes!!)).getLong("resent"))
    }

    /** Given a failing link, when the phone mirrors, then the error kind is the status and the next good mirror clears it. */
    @Test
    fun linkErrorInStatus() {
        val rig = WearRig("w1")
        val good = rig.phoneLink
        rig.newPhone(rig.net.failing("phone", "unavailable"))
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        assertEquals("unavailable", rig.phone.status().getString("lastError"))
        assertFalse(rig.phone.status().getBoolean("mirroring"))
        rig.newPhone(good)
        rig.phone.mirror()
        rig.settle()
        assertTrue(rig.phone.status().isNull("lastError"))
        assertTrue(rig.phone.status().getBoolean("watchAppInstalled"))
        assertEquals(toggleConfig, rig.mirrored("w1", a, "config:w"))
    }

    /** Given a live activity action on the watch, when it reaches the phone, then the queue holds `activity.<id>` exactly once. */
    @Test
    fun activityAction() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.watch().activityTap(a, "delivery-42", "track")
        rig.settle()
        val q = rig.pending(a)
        assertEquals(1, q.size)
        assertEquals("activity.delivery-42", q[0].getString("widgetId"))
        assertEquals("track", q[0].getString("action"))
        rig.phone.receive(rig.net.items("phone").filter { it.path == WearWire.PATH_OUTBOX })
        rig.settle()
        assertEquals(1, rig.pending(a).size)
    }

    /** Given a mirror event queued before the phone store was reset, when the watch handles it after the new epoch's context, then it applies the item as it is now: the epoch never steps back and no tap synced with the new epoch is dropped. */
    @Test
    fun staleEventAppliesTheCurrentItem() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        val old = rig.net.items("w1").single { it.path == WearWire.PATH_MIRROR }
        rig.prefs("phone", a).edit().clear().commit()
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        val epoch = rig.epoch(a)
        rig.net.disconnect("phone")
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        rig.watch().receive(listOf(old))
        rig.settle()
        assertEquals(epoch, rig.store("w1", a)[WearWire.MIRROR_EPOCH])
        assertEquals(0, rig.watch().status().getInt("dropped"))
        assertEquals(1, rig.watch().status().getInt("pending"))
    }

    /** Given selections per surface id, when stored and read, then each is independent and survives a new WatchMirror. */
    @Test
    fun selections() {
        val rig = WearRig("w1")
        rig.watch().select("tile", 1, Placement(a, "w", null))
        rig.watch().select("tile", 2, Placement(b, "z", "p"))
        rig.newWatch("w1")
        assertEquals(Placement(a, "w", null), rig.watch().selection("tile", 1))
        assertEquals(Placement(b, "z", "p"), rig.watch().selection("tile", 2))
        assertNull(rig.watch().selection("complication", 1))
        rig.watch().select("tile", 1, null)
        assertNull(rig.watch().selection("tile", 1))
    }

    /** Given a watch tap the phone app takes and rejects (drains `pending_actions`, no state write), when the phone's `taken` moves, then the context reaches the watch and its overlay clears: the watch shows the phone state again. */
    @Test
    fun rejectedTapOverlayClears() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        rig.settle()
        assertEquals(1, rig.pending(a).size)
        assertEquals(true, state(rig, "w1", a))
        rig.write(a, "pending_actions" to "[]")
        rig.settle()
        assertEquals(false, state(rig, "phone", a))
        assertEquals("the watch shows the phone state once the tap is taken", false, state(rig, "w1", a))
    }

    /** Given a tap applied through the request path, when GMS still delivers the pre-ack outbox item, then the phone applies nothing again and forces no resend. */
    @Test
    fun staleItemAfterRequestForcesNoResend() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.tap("w1", Placement(a, "w", null), WearRig.toggle("on"))
        val stale = WearWire.outboxContext(mapOf(a to rig.store("w1", a)))
        rig.settle()
        val forced = rig.logs.count { it.contains("force=true") }
        rig.phone.receive(listOf(git.s00d.widgets.wear.WearItem("w1", WearWire.PATH_OUTBOX, stale.toString().toByteArray(), emptyMap())))
        rig.settle()
        assertEquals(1, rig.pending(a).size)
        assertEquals("an applied outbox needs no forced resend", forced, rig.logs.count { it.contains("force=true") })
    }

    /** Given a watch store restored from a backup (an older outbox under an id the phone has applied further), when the watch taps again, then the restored outbox is not reused: the tap goes out under a new id and is applied. */
    @Test
    fun restoredOutboxTapsAreNotLost() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        rig.tap("w1", Placement(a, "w", null), JSONObject().put("action", "go"))
        rig.settle()
        val backup = rig.store("w1", a).getValue(WearWire.OUTBOX)
        repeat(2) { rig.tap("w1", Placement(a, "w", null), JSONObject().put("action", "go")); rig.settle() }
        assertEquals(3, rig.pending(a).size)
        rig.prefs("w1", a).edit().putString(WearWire.OUTBOX, backup).commit() // restored prefs
        rig.installDir("w1").deleteRecursively() // no-backup files are not restored
        rig.tap("w1", Placement(a, "w", null), JSONObject().put("action", "go"))
        rig.settle()
        assertEquals("the tap after the restore is applied", 4, rig.pending(a).size)
        assertTrue(rig.logs.any { it.startsWith("w1: outbox ") && it.endsWith("not made by this install (restored): a new outbox") })
    }

    /** Given a source response cached for a widget that has no placement any more, when the phone mirrors, then only placed widgets' responses travel. */
    @Test
    fun onlyPlacedSourcesTravel() {
        val rig = WearRig("w1")
        rig.sourceBytes["fetched:w|$a"] = """{"v":1}""".toByteArray()
        rig.sourceBytes["fetched:gone|$a"] = """{"v":2}""".toByteArray()
        rig.sources[a] = mutableMapOf(
            "w" to SourceFetch.Cached(JSONObject("""{"v":1}"""), 1000L, null),
            "gone" to SourceFetch.Cached(JSONObject("""{"v":2}"""), 1000L, null),
        )
        rig.write(a, "config:w" to toggleConfig)
        rig.settle()
        assertEquals(setOf("fetched:w"), WearWire.storedExtras(rig.store("w1", a)).blobs.keys)
    }
}
