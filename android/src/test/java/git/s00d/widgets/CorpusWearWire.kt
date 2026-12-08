package git.s00d.widgets

import git.s00d.widgets.wear.WearWire
import git.s00d.widgets.wear.WireJson
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** A fixture file of `tests/fixtures/watch`. */
internal fun watchFixture(name: String): JSONObject =
    JSONObject(File(System.getProperty("fixtures.root") ?: "../tests/fixtures", "watch/$name.json").readText())

/** A JSON object of strings as a store map. */
internal fun storeMap(o: JSONObject): MutableMap<String, String> =
    o.keys().asSequence().associateWith { o.getString(it) }.toMutableMap()

/** A store as compared with a fixture: `__meta_*` (and [drop]) left out, JSON values parsed, canonical. */
internal fun comparable(map: Map<String, Any?>, drop: Set<String> = emptySet()): Any? =
    canon(JSONObject().also { o ->
        for ((k, v) in map) if (!k.startsWith("__meta_") && k !in drop) {
            o.put(k, (v as? String)?.let { WidgetCodec.text(it) }?.let { s -> WireJson.obj(s) ?: WireJson.arr(s) ?: s } ?: v)
        }
    })

private fun JSONObject.asMap(): Map<String, Any?> = keys().asSequence().associateWith { opt(it) }

/**
 * The ADR 0013 wire on Wear OS (ADR 0014 §3.1): `WearWire` runs `tests/fixtures/watch/{mirror,
 * outbox,reset}.json` both ways, the files `WatchBridge.swift` and `TauriWatchMirror` run.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusWearWire {
    private val counter = intArrayOf(0)
    private fun ids() = { "ID${++counter[0]}" }

    /** Given the phone store of `mirror.json`, when its context is built, then it is the fixture's (mirrored keys, epoch, nonce, ack; nothing else). */
    @Test
    fun phoneContext() {
        val f = watchFixture("mirror")
        assertEquals(WireJson.list(f.getJSONArray("mirroredPrefixes")), WearWire.MIRRORED_PREFIXES)
        val g = f.getString("group")
        val ctx = WearWire.context(mapOf(g to storeMap(f.getJSONObject("iphoneStore"))))
        assertEquals(canon(f.getJSONObject("context")), canon(ctx))
    }

    /** Given the watch store of `mirror.json`, when the phone context arrives, then mirrored keys are replaced, own keys stay, the acked envelopes leave; the same context again writes nothing; a wrong version or a foreign group applies nothing. */
    @Test
    fun watchAppliesMirror() {
        val f = watchFixture("mirror")
        val g = f.getString("group")
        val context = f.getJSONObject("context")
        val map = storeMap(f.getJSONObject("watchStoreBefore"))
        val first = WearWire.applyContext(context, g, map, ids())
        assertTrue(first.mirrored)
        assertTrue(first.outboxChanged)
        assertFalse(first.extrasChanged)
        assertEquals(comparable(f.getJSONObject("watchStoreAfter").asMap()), comparable(map))

        val after = map.toMap()
        val again = WearWire.applyContext(context, g, map, ids())
        assertEquals(WearWire.Applied(false, false, false, false), again)
        assertEquals(after, map)

        val v2 = JSONObject(context.toString()).put("v", 2)
        assertEquals(WearWire.Applied(false, false, false, false), WearWire.applyContext(v2, g, map, ids()))
        assertEquals(WearWire.Applied(false, false, false, false), WearWire.applyContext(context, "group.other", map, ids()))
        assertEquals(after, map)
        assertEquals(listOf(g), WearWire.groupsOf(context))
        assertEquals(emptyList<String>(), WearWire.groupsOf(v2))
    }

    /** Given the watch context of `outbox.json`, when the phone applies it, then the envelopes above the id's seq join the queue once (group set, the malformed one dropped) and the seq moves; replayed and empty outboxes change nothing; the ack then drops the envelopes up to it. */
    @Test
    fun outboxBothWays() {
        val f = watchFixture("outbox")
        val g = f.getString("group")
        val boxes = WearWire.outboxes(f.getJSONObject("context"))
        assertEquals(1, boxes.size)
        val box = boxes[0]
        assertEquals(g, box.group)
        assertEquals("W1", box.id)
        val map = storeMap(f.getJSONObject("iphoneStoreBefore"))
        assertTrue(WearWire.apply(box, map))
        assertEquals(comparable(f.getJSONObject("iphoneStoreAfter").asMap()), comparable(map, setOf(WearWire.INFLIGHT)))
        val applied = map.toMap()
        assertFalse("a replayed context", WearWire.apply(box, map))
        assertFalse("an empty outbox", WearWire.apply(box.copy(envelopes = JSONArray()), map))
        assertEquals(applied, map)

        // The watch: its outbox context is the fixture's (`dropped` stays home), then the ack.
        val watch = mutableMapOf(WearWire.OUTBOX to WireJson.text(f.getJSONObject("watchOutbox")))
        assertEquals(canon(f.getJSONObject("context")), canon(WearWire.outboxContext(mapOf(g to watch))))
        val ack = JSONObject().put("W1", f.getInt("ack")).put("W0", 99)
        assertTrue(WearWire.syncOutbox(watch, "E1", ack))
        assertEquals(canon(f.getJSONObject("watchOutboxAfterAck")), canon(WearWire.outbox(watch)))
        assertFalse("a repeated ack drops nothing", WearWire.syncOutbox(watch, "E1", ack))
        assertFalse(WearWire.syncOutbox(watch, "E1", JSONObject().put("W1", 1)))
    }

    /** Given a wrong version, a non App Group id or an entry without `id` / `seqStart`, when outboxes are read, then none is (trust boundary). */
    @Test
    fun foreignOutboxesParseNothing() {
        val ok = JSONObject().put("id", "W").put("seqStart", 1).put("envelopes", JSONArray())
        fun ctx(v: Int, g: String, e: JSONObject) = JSONObject().put("v", v).put("outbox", JSONObject().put(g, e))
        assertEquals(1, WearWire.outboxes(ctx(1, "group.a", ok)).size)
        assertEquals(0, WearWire.outboxes(ctx(2, "group.a", ok)).size)
        assertEquals(0, WearWire.outboxes(ctx(1, "notgroup.a", ok)).size)
        assertEquals(0, WearWire.outboxes(ctx(1, "group.a b", ok)).size)
        assertEquals(0, WearWire.outboxes(ctx(1, "group.a", JSONObject(ok.toString()).put("id", ""))).size)
        assertEquals(0, WearWire.outboxes(ctx(1, "group.a", JSONObject(ok.toString()).put("seqStart", -1))).size)
        // Out of range: an infinite or 2^63+ seq is rejected, not clamped to Long.MAX_VALUE.
        val big = JSONObject("""{"id":"W","seqStart":9.3e18,"envelopes":[]}""")
        assertEquals(0, WearWire.outboxes(ctx(1, "group.a", big)).size)
        assertEquals(null, WireJson.seq(Double.POSITIVE_INFINITY))
        assertEquals(null, WireJson.seq(9.223372036854775807E18))
        assertEquals(9_007_199_254_740_992L, WireJson.seq(9.007199254740992E15))
    }

    /** Given a reset phone store (`reset.json`), when its context arrives, then the mirror applies by content, the outbox synced with E1 drops its envelopes (counted) and takes E2; an outbox that never synced keeps them; the phone applies nothing from the old epoch. */
    @Test
    fun resetBothWays() {
        val f = watchFixture("reset")
        val g = f.getString("group")
        val map = storeMap(f.getJSONObject("watchStoreBefore"))
        map[WearWire.OUTBOX] = WireJson.text(f.getJSONObject("outboxSyncedWithOldStore"))
        val applied = WearWire.applyContext(f.getJSONObject("context"), g, map, ids())
        assertTrue("same nonce, new store: compared by content", applied.mirrored)
        assertTrue(applied.outboxChanged)
        assertTrue(applied.epochChanged || map.text(WearWire.MIRROR_EPOCH) == "E2")
        assertEquals(comparable(f.getJSONObject("watchStoreAfter").asMap()), comparable(map))

        val never = mutableMapOf(WearWire.OUTBOX to WireJson.text(f.getJSONObject("outboxNeverSynced")))
        assertTrue(WearWire.syncOutbox(never, "E2", null))
        assertEquals(canon(f.getJSONObject("outboxNeverSyncedAfter")), canon(WearWire.outbox(never)))

        val store = storeMap(f.getJSONObject("iphoneStoreAfterReset"))
        val phone = store.toMutableMap()
        fun box(o: JSONObject) = WearWire.outboxes(JSONObject().put("v", 1).put("outbox", JSONObject().put(g, o))).single()
        assertFalse(WearWire.apply(box(f.getJSONObject("outboxSyncedWithOldStore")), phone))
        assertFalse(WearWire.apply(box(f.getJSONObject("outboxNeverSynced")), phone))
        assertEquals(store, phone)
        assertTrue(WearWire.apply(box(f.getJSONObject("outboxNeverSyncedAfter")), phone))
        assertEquals(mapOf("W2" to 1L), WearWire.applied(phone))
    }

    /** Given an applied phone context, when it arrives again, then the outbox is not sent again; when it is the phone's forced resend (`resent`: the phone got an older outbox than the watch's last), then the watch sends its outbox again, once per stamp: a forced context redelivered at activation sends nothing (watch-e2e step 9; the same rule as `TauriWatchMirror.apply`). */
    @Test
    fun forcedPhoneContextResendsTheOutbox() {
        val f = watchFixture("reset")
        val g = f.getString("group")
        val map = storeMap(f.getJSONObject("watchStoreBefore"))
        val ctx = f.getJSONObject("context")
        WearWire.applyContext(ctx, g, map, ids())
        assertFalse("a repeat sends nothing", WearWire.applyContext(ctx, g, map, ids()).outboxChanged)
        val forced = JSONObject(ctx.toString()).put("resent", 1_765_100_000_000L)
        assertTrue("a forced context: send again", WearWire.applyContext(forced, g, map, ids()).outboxChanged)
        assertFalse("the same forced context redelivered: answered once", WearWire.applyContext(forced, g, map, ids()).outboxChanged)
        val again = JSONObject(ctx.toString()).put("resent", 1_765_100_000_001L)
        assertTrue("a new forced resend: send again", WearWire.applyContext(again, g, map, ids()).outboxChanged)
        assertFalse(WearWire.applyContext(forced, "group.other", map, ids()).outboxChanged)
    }

    /** Given two watch taps on a mirrored placement, when forwarded, then the replica draws each at once and a new outbox (fresh id, no peer, seq from 1) holds the raw taps; after the ack the next tap counts on; the cap and the byte budget drop the oldest. */
    @Test
    fun forwardTapAndCaps() {
        val g = "group.a"
        val map = mutableMapOf("config:default" to """{"version":1,"state":{"on":false}}""")
        val tap = JSONObject().put("set", JSONObject().put("on", "\$toggle"))
        WearWire.forwardTap(tap, g, "default", null, null, map, 500, ids())
        assertEquals(canon(JSONObject().put("on", true)), canon(WireJson.obj(map.text("state:default"))))
        WearWire.forwardTap(tap, g, "default", "nyc", null, map, 900, ids())
        assertEquals(canon(JSONObject().put("on", false)), canon(WireJson.obj(map.text("state:default#nyc"))))
        val box = WearWire.outbox(map)!!
        assertEquals("ID1", box.getString("id"))
        assertFalse(box.has("peer"))
        assertEquals(1, box.getInt("seqStart"))
        assertEquals(
            canon(JSONArray("""[{"action":"${'$'}tap","payload":"{\"action\":null,\"instance\":null,\"payload\":null,\"set\":{\"on\":\"${'$'}toggle\"}}","ts":500,"widgetId":"default"},{"action":"${'$'}tap","payload":"{\"action\":null,\"instance\":\"nyc\",\"payload\":null,\"set\":{\"on\":\"${'$'}toggle\"}}","ts":900,"widgetId":"default"}]""")),
            canon(box.getJSONArray("envelopes")),
        )
        assertFalse(map.containsKey(WidgetStoreKeys.PENDING_ACTIONS))
        assertTrue(WearWire.syncOutbox(map, "E1", JSONObject().put("ID1", 1)))
        WearWire.forwardTap(JSONObject().put("action", "next"), g, "default", null, null, map, 2000, ids())
        val last = WearWire.outbox(map)!!
        assertEquals("E1", last.getString("peer"))
        assertEquals(2, last.getInt("seqStart"))
        assertEquals(2, last.getJSONArray("envelopes").length())

        val capped = mutableMapOf<String, String>()
        repeat(WearWire.OUTBOX_CAP + 6) { WearWire.forwardTap(JSONObject().put("action", "a$it"), g, "w", null, null, capped, it.toLong(), ids()) }
        var o = WearWire.outbox(capped)!!
        assertEquals(WearWire.OUTBOX_CAP, o.getJSONArray("envelopes").length())
        assertEquals(6, o.getInt("dropped"))
        assertEquals(7, o.getInt("seqStart"))
        val big = "x".repeat(WearWire.OUTBOX_BUDGET)
        WearWire.forwardTap(JSONObject().put("action", "big").put("payload", big), g, "w", null, null, capped, 999, ids())
        o = WearWire.outbox(capped)!!
        assertTrue(WireJson.text(WearWire.outboxContext(mapOf(g to capped))).toByteArray().size <= WearWire.OUTBOX_BUDGET)
        assertEquals(6 + WearWire.OUTBOX_CAP + 1, o.getInt("dropped"))
        assertEquals(0, o.getJSONArray("envelopes").length())
        assertEquals(canon(JSONObject().put("pending", 0).put("dropped", 6 + WearWire.OUTBOX_CAP + 1).put("synced", false)),
            canon(WearWire.outboxStatus(mapOf(g to capped))))
    }

    /** Given a watch tap drawn locally, when the phone's ack context still carries the old state, then the tap stays drawn until the phone app took it; a tap the outbox gives up (reset store) is undrawn. */
    @Test
    fun localTapStaysUntilTaken() {
        val g = "group.a"
        val config = """{"version":1,"state":{"done":false}}"""
        val map = mutableMapOf<String, String>()
        fun context(epoch: String = "E1", nonce: Int, state: String?, ack: Int? = null, taken: Int? = null): JSONObject {
            val m = JSONObject().put("config:w", config)
            state?.let { m.put("state:w", it) }
            val c = JSONObject().put("v", 1).put("groups", JSONObject().put(g, JSONObject().put("epoch", epoch).put("nonce", nonce).put("map", m)))
            val id = WearWire.outbox(map)?.optString("id") ?: ""
            ack?.let { c.put("ack", JSONObject().put(g, JSONObject().put(id, it))) }
            taken?.let { c.put("taken", JSONObject().put(g, JSONObject().put(id, it))) }
            return c
        }
        fun done() = (WidgetStoreKeys.readState({ map.text(it) }, "w", null, JSONObject(config).opt("state")) as JSONObject).opt("done")
        WearWire.applyContext(context(nonce = 1, state = null), g, map, ids())
        assertEquals(false, done())
        WearWire.forwardTap(JSONObject().put("set", JSONObject().put("done", "\$toggle")), g, "w", null, null, map, 1, ids())
        assertEquals(true, done())
        WearWire.applyContext(context(nonce = 2, state = null, ack = 1, taken = 0), g, map, ids())
        assertEquals("acked, not yet taken: still drawn", true, done())
        WearWire.applyContext(context(nonce = 3, state = """{"done":true}""", ack = 1), g, map, ids())
        assertEquals(true, done())
        assertFalse(map.containsKey(WearWire.LOCAL))

        WearWire.forwardTap(JSONObject().put("set", JSONObject().put("done", "\$toggle")), g, "w", null, null, map, 2, ids())
        assertEquals(false, done())
        WearWire.applyContext(context(epoch = "E2", nonce = 1, state = """{"done":true}"""), g, map, ids())
        assertEquals("given up on a reset store: the phone's value again", true, done())
    }

    /** Given a context, when its nonce changes alone, then the digest stays; a map, ack, `taken` (a rejected tap must reach the watch to clear its overlay), extras or activities change moves it. */
    @Test
    fun digestIgnoresNonceOnly() {
        val f = watchFixture("mirror")
        val ctx = f.getJSONObject("context")
        val d = WearWire.digest(ctx)
        val bumped = JSONObject(ctx.toString())
        bumped.getJSONObject("groups").getJSONObject(f.getString("group")).put("nonce", 99)
        assertEquals(d, WearWire.digest(bumped))
        assertNotEquals(d, WearWire.digest(JSONObject(ctx.toString()).put("taken", JSONObject().put(f.getString("group"), JSONObject().put("W1", 1)))))
        val img = JSONObject(ctx.toString())
        img.getJSONObject("groups").getJSONObject(f.getString("group")).put("blobs", JSONObject().put("image:asset:a", "0".repeat(64)))
        assertNotEquals(d, WearWire.digest(img))
        assertNotEquals(d, WearWire.digest(JSONObject(ctx.toString()).put("activities", JSONObject().put("x", 1))))
    }

    /** Given an outbox that applied nothing, then a resend is needed only when it is synced with another epoch or holds a tap past the id's applied seq: a stale copy of applied taps needs none. */
    @Test
    fun needsResendOnlyForMissedTaps() {
        val envs = JSONArray().put(JSONObject().put("action", "a").put("widgetId", "w")).put(JSONObject().put("action", "b").put("widgetId", "w"))
        val box = WearWire.Outbox("group.a", "W1", "E1", 1, envs)
        assertFalse("all applied already", WearWire.needsResend(box, applied = false, epoch = "E1", done = 2))
        assertTrue("one past the applied seq", WearWire.needsResend(box, applied = false, epoch = "E1", done = 1))
        assertTrue("another epoch", WearWire.needsResend(box, applied = false, epoch = "E2", done = 2))
        assertFalse("applied now", WearWire.needsResend(box, applied = true, epoch = "E1", done = 0))
        // After a phone store reset the watch's emptied outbox keeps seqStart 2 over a store
        // that applied nothing: no tap to send, so no forced context (it looped on the e2e).
        val empty = WearWire.Outbox("group.a", "W1", "E1", 2, JSONArray())
        assertFalse("empty outbox", WearWire.needsResend(empty, applied = false, epoch = "E1", done = 0))
        assertTrue("empty, another epoch", WearWire.needsResend(empty, applied = false, epoch = "E2", done = 0))
    }

    /** Given two groups whose outboxes each fit the budget alone, when sent together, then the context stays within the budget: the second waits. */
    @Test
    fun outboxContextCapsTheTotal() {
        val big = "x".repeat(WearWire.OUTBOX_BUDGET * 2 / 3)
        val maps = listOf("group.a", "group.b").associateWith { g ->
            mutableMapOf<String, String>().also { WearWire.forwardTap(JSONObject().put("action", "a").put("payload", big), g, "w", null, null, it, 1, ids()) }
        }
        val ctx = WearWire.outboxContext(maps)
        assertEquals(listOf("group.a"), ctx.getJSONObject("outbox").keys().asSequence().toList())
        assertTrue(WireJson.text(ctx).toByteArray().size <= WearWire.OUTBOX_BUDGET)
    }

    /** Given applied seqs of several outbox ids, when an id stays silent past the TTL, then it is forgotten; one without a stamp (an older install) is stamped, not dropped. */
    @Test
    fun appliedIdsSilentPastTheTtlAreForgotten() {
        val map = mutableMapOf(WearWire.EPOCH to "E1", WearWire.APPLIED to """{"OLD":3}""")
        fun box(id: String) = WearWire.Outbox("group.a", id, "E1", 1, JSONArray().put(JSONObject().put("action", "a").put("widgetId", "w")))
        val t0 = 1_765_100_000_000L
        assertTrue(WearWire.apply(box("A"), map, t0))
        assertEquals(mapOf("OLD" to 3L, "A" to 1L), WearWire.applied(map))
        assertTrue(WearWire.apply(box("B"), map, t0 + WearWire.APPLIED_TTL_MS / 2))
        assertEquals(setOf("OLD", "A", "B"), WearWire.applied(map).keys)
        assertTrue(WearWire.apply(box("C"), map, t0 + WearWire.APPLIED_TTL_MS + 1))
        assertEquals(setOf("B", "C"), WearWire.applied(map).keys)
    }

    /** Given a future that fails, times out or is interrupted, when awaited quietly, then the caller gets false and a log line, never the exception (a listener service thread survives). */
    @Test
    fun awaitQuietlyNeverThrows() {
        val logs = mutableListOf<String>()
        val failed = java.util.concurrent.CompletableFuture<Unit>().apply { completeExceptionally(IllegalStateException("gms")) }
        assertFalse(git.s00d.widgets.wear.awaitQuietly(failed, 1, "put", logs::add))
        assertFalse(git.s00d.widgets.wear.awaitQuietly(java.util.concurrent.CompletableFuture<Unit>(), 0, "put", logs::add))
        assertTrue(git.s00d.widgets.wear.awaitQuietly(java.util.concurrent.CompletableFuture.completedFuture(Unit), 1, "put", logs::add))
        assertEquals(2, logs.size)
    }

    /** Given the stores of `placements.json`, when the placements are listed, then they are the fixture's keys and titles, in order (the file `TauriWatchMirror.placements` runs too). */
    @Test
    fun placementsOfEveryGroup() {
        val f = watchFixture("placements")
        val maps = f.getJSONObject("maps").let { m -> m.keys().asSequence().associateWith { storeMap(m.getJSONObject(it)) } }
        val want = WireJson.list(f.getJSONArray("placements")).map { it as JSONObject }
        val got = git.s00d.widgets.wear.Placements.all(maps)
        assertEquals(want.map { it.getString("key") }, got.map { it.key() })
        assertEquals(want.map { it.getString("title") }, got.map { git.s00d.widgets.wear.Placements.title(it, maps) })
        assertEquals(got, got.map { git.s00d.widgets.wear.Placement.parse(it.key()) })
    }
}
