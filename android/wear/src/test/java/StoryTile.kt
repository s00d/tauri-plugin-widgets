package git.s00d.widgets

import android.os.Looper
import androidx.wear.protolayout.proto.DeviceParametersProto
import androidx.wear.protolayout.proto.StateProto
import androidx.wear.tiles.RequestBuilders
import androidx.wear.tiles.TileBuilders
import androidx.wear.tiles.TileService
import androidx.wear.tiles.proto.RequestProto
import androidx.wear.tiles.testing.TestTileClient
import com.google.common.util.concurrent.ListenableFuture
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.TauriTileService
import git.s00d.widgets.wear.TileSurface
import git.s00d.widgets.wear.WatchApp
import git.s00d.widgets.wear.WatchRuntime
import git.s00d.widgets.wear.WearTap
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** The tile (ADR 0014 §5.1, §5.2) through `tiles-testing` over the watch runtime and a fake phone. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StoryTile {
    private val a = "group.e2e.a"
    private val b = "group.e2e.b"
    private val toggle = """{"version":1,"small":{"type":"vstack","children":[{"type":"text","content":"lamp {{state.on}}"},""" +
        """{"type":"toggle","label":"Lamp","isOn":"{{state.on}}","set":{"on":"${'$'}toggle"}}]},"state":{"on":false}}"""
    private fun textConfig(s: String) = """{"version":1,"small":{"type":"text","content":"$s"}}"""

    private lateinit var rig: WearRig
    private val updates = mutableListOf<Class<out TileService>>()
    private lateinit var client: TestTileClient<TauriTileService>

    @Before
    fun setUp() {
        rig = WearRig("w")
        val r = WatchRuntime.start(rig.ctx, rig.net.link("w"), rig.execs.getValue("w"), rig.clock::now) { rig.logs += "w: $it" }
        rig.useWatch("w", r.mirror)
        WatchRuntime.updater = { _, k -> updates += k }
        client = TestTileClient(TauriTileService()) { it.run() }
    }

    @After
    fun tearDown() {
        WatchRuntime.updater = { c, k -> TileService.getUpdater(c).requestUpdate(k) }
    }

    private fun <T> ListenableFuture<T>.await(): T {
        shadowOf(Looper.getMainLooper()).idle()
        assertTrue("future done", isDone)
        return get()
    }

    /** One request through the client; `TestTileClient` sends every request and event as tile [CLIENT_TILE]. */
    private fun request(clicked: String = ""): TileBuilders.Tile = client.requestTile(
        RequestBuilders.TileRequest.fromProto(
            RequestProto.TileRequest.newBuilder().setTileId(CLIENT_TILE)
                .setCurrentState(StateProto.State.newBuilder().setLastClickableId(clicked))
                .setDeviceConfiguration(DeviceParametersProto.DeviceParameters.newBuilder().setScreenWidthDp(227).setScreenHeightDp(227))
                .build(),
        ),
    ).await()

    private fun dump(t: TileBuilders.Tile): String =
        t.tileTimeline!!.timelineEntries.single().layout!!.root!!.toLayoutElementProto().toString()

    private fun sel(p: Placement) = TileSurface.SELECT + p.key()

    /** A picker row's id in a dump: `sel:<frame stamp>:<placement>`. */
    private fun String.hasRow(key: String) = Regex("sel:[0-9]+:" + Regex.escape(key)).containsMatchIn(this)

    private fun mirrored(vararg configs: Pair<String, Pair<String, String>>) {
        configs.forEach { (g, kv) -> rig.write(g, "config:${kv.first}" to kv.second) }
        rig.settle()
    }

    /** Given two groups with widgets and a new tile, when it is requested, then it draws picker rows (one per placement, `sel:` load actions) and a "More…" launch to the picker. */
    @Test
    fun newTileDrawsThePicker() {
        mirrored(a to ("w1" to textConfig("one")), b to ("w2" to textConfig("two")))
        val d = dump(request())
        assertTrue(d, d.hasRow("$a|w1") && d.hasRow("$b|w2"))
        assertTrue(d.contains("More")) // the proto text escapes the ellipsis
        assertTrue(d.contains(WatchApp.PICKER_ACTIVITY))
    }

    /** Given an empty mirror, when a tile is requested, then it says to open the phone app. */
    @Test
    fun emptyMirrorSaysOpenThePhone() {
        assertTrue(dump(request()).contains(TileSurface.NO_WIDGETS))
    }

    /** Given the picker, when a row is tapped, then the selection is stored, the placement is drawn in the same response and stays drawn on later requests, with a switch to the picker. */
    @Test
    fun pickingAPlacementDrawsIt() {
        mirrored(a to ("w1" to textConfig("one")), b to ("w2" to textConfig("two")))
        val d = dump(request(sel(Placement(b, "w2", null))))
        assertTrue(d, d.contains("\"two\""))
        assertTrue(d.contains(WatchApp.PICKER_ACTIVITY))
        assertEquals(Placement(b, "w2", null), WatchRuntime.get(rig.ctx)!!.mirror.selection(TileSurface.SURFACE, CLIENT_TILE))
        assertTrue(dump(request()).contains("\"two\""))
    }

    /** Given two tile instances, when each picks a placement, then each draws its own. */
    @Test
    fun twoTilesAreIndependent() {
        mirrored(a to ("w1" to textConfig("one")), b to ("w2" to textConfig("two")))
        val surface = WatchRuntime.get(rig.ctx)!!.tile
        fun d(id: Int, clicked: String? = null) = surface.request(id, clicked, 227f, 227f).root.toLayoutElementProto().toString()
        d(1, sel(Placement(a, "w1", null)))
        d(2, sel(Placement(b, "w2", null)))
        assertTrue(d(1).contains("\"one\""))
        assertTrue(d(2).contains("\"two\""))
    }

    /** Given a tile with a selection, when the service gets its remove event, then that selection goes (a re-added tile shows the picker) and others stay. */
    @Test
    fun removeDropsTheSelection() {
        mirrored(a to ("w1" to textConfig("one")))
        val surface = WatchRuntime.get(rig.ctx)!!.tile
        val mirror = WatchRuntime.get(rig.ctx)!!.mirror
        surface.request(REMOVED_TILE, sel(Placement(a, "w1", null)), 227f, 227f)
        surface.request(7, sel(Placement(a, "w1", null)), 227f, 227f)
        client.sendOnTileRemovedEvent().await()
        assertNull(mirror.selection(TileSurface.SURFACE, REMOVED_TILE))
        assertEquals(Placement(a, "w1", null), mirror.selection(TileSurface.SURFACE, 7))
        assertTrue(surface.request(REMOVED_TILE, null, 227f, 227f).root.toLayoutElementProto().toString().hasRow("$a|w1"))
    }

    /** Given a selected placement that leaves the mirror, when the tile is requested, then the picker is drawn. */
    @Test
    fun vanishedPlacementDrawsThePicker() {
        mirrored(a to ("w1" to textConfig("one")), a to ("w2" to textConfig("two")))
        request(sel(Placement(a, "w2", null)))
        rig.write(a, "config:w2" to null)
        rig.settle()
        val d = dump(request())
        assertTrue(d, d.hasRow("$a|w1"))
        assertFalse(d.contains("\"two\""))
    }

    /** Given a drawn toggle, when it is tapped, then the response already shows the new value, the outbox reaches the phone once, and the tiles are asked to update. */
    @Test
    fun toggleTapDrawsTheNewValueAtOnce() {
        val p = Placement(a, "lamp", null)
        mirrored(a to ("lamp" to toggle))
        val before = dump(request(sel(p)))
        assertTrue(before, before.contains("lamp false"))
        val id = WearTap.encode(p, JSONObject().put("set", JSONObject().put("on", "\$toggle")))
        assertTrue(before.contains("t1:"))
        updates.clear()
        val after = dump(request(id))
        assertTrue(after, after.contains("lamp true"))
        assertTrue(updates.contains(TauriTileService::class.java))
        rig.settle()
        val q = rig.pending(a)
        assertEquals(1, q.size)
        assertEquals("lamp", q[0].getString("widgetId"))
    }

    /** Given a button with a large payload (8 KiB), when its id comes back as the clicked id, then the phone receives the payload whole. */
    @Test
    fun largestTapRoundTrips() {
        val big = "x".repeat(8192)
        val config = JSONObject().put("version", 1).put("small", JSONObject().put("type", "button").put("label", "Go")
            .put("action", "go").put("payload", JSONObject().put("blob", big))).toString()
        val p = Placement(a, "btn", null)
        rig.write(a, "config:btn" to config)
        rig.settle()
        request(sel(p))
        request(WearTap.encode(p, JSONObject().put("action", "go").put("payload", JSONObject().put("blob", big))))
        rig.settle()
        val q = rig.pending(a)
        assertEquals(1, q.size)
        assertEquals(big, JSONObject(q[0].getString("payload")).getJSONObject("payload").getString("blob"))
    }

    /** Given scheduled entries, a source and a timer, when drawn, then the freshness is the nearest of them; a plain widget is push only (0). */
    @Test
    fun freshnessFollowsTheConfig() {
        val now = rig.clock.ms
        val entries = JSONObject().put("version", 1).put("small", JSONObject().put("type", "text").put("content", "a"))
            .put("entries", JSONArray().put(JSONObject().put("at", now + 5 * 60_000L).put("small", JSONObject().put("type", "text").put("content", "b"))))
        val timer = """{"version":1,"small":{"type":"timer","targetDate":"2030-01-01T00:00:00Z"}}"""
        val source = """{"version":1,"small":{"type":"text","content":"x"},"source":{"url":"https://example.com/a.json","refreshMinutes":30}}"""
        mirrored(a to ("e" to entries.toString()), a to ("t" to timer), a to ("s" to source), a to ("p" to textConfig("plain")))
        assertEquals(5 * 60_000L, request(sel(Placement(a, "e", null))).freshnessIntervalMillis)
        assertEquals(60_000L, request(sel(Placement(a, "t", null))).freshnessIntervalMillis)
        assertEquals(30 * 60_000L, request(sel(Placement(a, "s", null))).freshnessIntervalMillis)
        assertEquals(0L, request(sel(Placement(a, "p", null))).freshnessIntervalMillis)
    }

    /** Given two equal glyphs and one other, when drawn, then two resources are registered (one per sha), the version names them, and a resources request serves them; a changed image changes the version. */
    @Test
    fun imagesAreResourcesByContent() {
        fun glyphs(second: String) = """{"version":1,"small":{"type":"hstack","children":[""" +
            """{"type":"image","systemName":"star","size":20},{"type":"image","systemName":"star","size":20},""" +
            """{"type":"image","systemName":"$second","size":20}]}}"""
        val p = Placement(a, "g", null)
        mirrored(a to ("g" to glyphs("heart")))
        val t = request(sel(p))
        val res = client.requestTileResourcesAsync(
            RequestBuilders.ResourcesRequest.fromProto(RequestProto.ResourcesRequest.newBuilder().setTileId(CLIENT_TILE).setVersion(t.resourcesVersion).build()),
        ).await()
        assertEquals(2, res.idToImageMapping.size)
        assertEquals(t.resourcesVersion, res.version)
        assertEquals(TileSurface.version(res.idToImageMapping.keys), t.resourcesVersion)
        res.idToImageMapping.keys.forEach { assertTrue(dump(t).contains(it)) }
        rig.write(a, "config:g" to glyphs("bolt"))
        rig.settle()
        assertNotEquals(t.resourcesVersion, request().resourcesVersion)
    }

    /** Given more image bytes than the tile budget, when drawn, then the inline images stay within it (downscaled or left out and traced). */
    @Test
    fun imagesStayWithinTheBudget() {
        val charts = JSONArray()
        repeat(8) { i ->
            val data = JSONArray()
            repeat(64) { j -> data.put(JSONObject().put("label", "p$j").put("value", (i * 7 + j * 13) % 50)) }
            charts.put(JSONObject().put("type", "chart").put("chartType", "bar").put("frame", JSONObject().put("width", 220).put("height", 220))
                .put("chartData", data))
        }
        val config = JSONObject().put("version", 1).put("small", JSONObject().put("type", "vstack").put("children", charts)).toString()
        val p = Placement(a, "c", null)
        rig.write(a, "config:c" to config)
        rig.settle()
        val t = request(sel(p))
        val res = client.requestTileResourcesAsync(
            RequestBuilders.ResourcesRequest.fromProto(RequestProto.ResourcesRequest.newBuilder().setTileId(CLIENT_TILE).setVersion(t.resourcesVersion).build()),
        ).await()
        val total = res.idToImageMapping.values.sumOf { it.inlineResource!!.data.size }
        assertTrue("total $total", total in 1..WireLimits.WATCH_TILE_IMAGE_BUDGET)
    }

    /** Given a tile service whose default placement is set and no selection, when requested, then that placement is drawn instead of the picker. */
    @Test
    fun defaultPlacementSkipsThePicker() {
        mirrored(a to ("w1" to textConfig("one")), a to ("w2" to textConfig("two")))
        val surface = WatchRuntime.get(rig.ctx)!!.tile
        val f = surface.request(5, null, 227f, 227f, Placement(a, "w2", null))
        assertTrue(f.root.toLayoutElementProto().toString().contains("\"two\""))
    }

    /** Given the runtime, when the mirror changes, then every tile service of the app (manifest) is asked to update. */
    @Test
    fun mirrorChangesRequestEveryTile() {
        assertEquals(listOf(TauriTileService::class.java), WatchRuntime.tileServices(rig.ctx))
        updates.clear()
        mirrored(a to ("w1" to textConfig("one")))
        assertTrue(updates.contains(TauriTileService::class.java))
    }

    /** Given layouts that fit, that fit only shrunk, and that need text below the floor, then the fit is as is, compact × scale (aspect kept), or overflowing at the floor. */
    @Test
    fun fitShrinksThenOverflows() {
        fun n(w0: Float, h0: Float, w: Float, h: Float) = { c: Boolean -> if (c) w to h else w0 to h0 }
        assertEquals(TileSurface.Fit(1f, false, false), TileSurface.fit(n(100f, 150f, 90f, 90f), 12f, 160f, 160f, false))
        assertEquals(TileSurface.Fit(1f, true, false), TileSurface.fit(n(100f, 285f, 150f, 128f), 10f, 160f, 160f, false))
        assertEquals(TileSurface.Fit(0.5f, true, false), TileSurface.fit(n(400f, 400f, 320f, 200f), 18f, 160f, 160f, false))
        val over = TileSurface.fit(n(400f, 400f, 394f, 86f), 11f, 160f, 160f, false)
        assertEquals(TileSurface.Fit(TileSurface.MIN_FONT_SP / 11f, true, true), over)
        // Text under the floor already (8 sp): a layout that fits at 1 is not overflowing.
        assertEquals(TileSurface.Fit(1f, true, false), TileSurface.fit(n(170f, 150f, 150f, 150f), 8f, 160f, 160f, false))
        // The app's row grows: only the width counts.
        assertEquals(TileSurface.Fit(1f, false, false), TileSurface.fit(n(150f, 900f, 0f, 0f), 12f, 160f, 160f, true))
    }

    /** Given a grid too dense for the font floor, when the tile draws it, then it draws what fits and an "Open ›" row that opens the app at the placement; the app frame scrolls it sideways. */
    @Test
    fun denseGridOpensTheApp() {
        val p = Placement(a, "dense", null)
        mirrored(a to ("dense" to java.io.File(System.getProperty("repo.root") ?: "../..", "tests/fixtures/wear/dense-grid.json").readText()))
        val d = dump(request(sel(p)))
        assertTrue(d, d.contains("open:$a|dense"))
        // Only whole columns: those that fit the square at the font floor, never a cut one.
        assertTrue(d, d.contains("\"Mon\"") && d.contains("\"9\""))
        assertFalse(d, d.contains("\"Sat\"") || d.contains("\"14\""))
        assertTrue(d.contains(WatchApp.WATCH_ACTIVITY))
        assertTrue(WatchRuntime.get(rig.ctx)!!.tile.frame(p, WatchRuntime.get(rig.ctx)!!.mirror.maps(), 227f, 227f, null).overflow)
        assertFalse(WatchRuntime.get(rig.ctx)!!.tile.frame(p, WatchRuntime.get(rig.ctx)!!.mirror.maps(), 227f, 227f, 1).overflow)
    }

    /** Given a drawn toggle, when the system repeats the last request with the same clicked id (a refresh), then the tap is not applied again: one envelope, the value stays. */
    @Test
    fun repeatedClickIsAppliedOnce() {
        val p = Placement(a, "lamp", null)
        mirrored(a to ("lamp" to toggle))
        request(sel(p))
        val id = WearTap.encode(p, JSONObject().put("set", JSONObject().put("on", "\$toggle")))
        assertTrue(dump(request(id)).contains("lamp true"))
        assertTrue(dump(request(id)).contains("lamp true"))
        rig.settle()
        assertEquals(1, rig.pending(a).size)
        assertTrue(rig.logs.any { it.endsWith("click repeated: not applied again") })
    }

    /** Given a picker drawn twice, then its rows' ids differ per frame (a second tap of the same row is a new click). */
    @Test
    fun pickerIdsDifferPerFrame() {
        mirrored(a to ("w1" to textConfig("one")))
        val ids = { d: String -> Regex("sel:[0-9]+:[^\"]+").findAll(d).map { it.value }.toList() }
        val first = ids(dump(request()))
        val second = ids(dump(request()))
        assertEquals(1, first.size)
        assertNotEquals(first, second)
    }

    /** Given a resources request for a version no longer cached, then the tile's own placement ([default] when it has no selection) is drawn again for it; a version no render gives answers with no images. */
    @Test
    fun resourcesOfAnEvictedVersion() {
        fun glyph(size: Int) = """{"version":1,"small":{"type":"image","systemName":"star","size":$size}}"""
        val p = Placement(a, "g", null)
        mirrored(a to ("g" to glyph(20)))
        val surface = WatchRuntime.get(rig.ctx)!!.tile
        val v = surface.request(5, null, 227f, 227f, p).version
        val o = Placement(a, "o", null)
        for (i in 1..20) {
            rig.write(a, "config:o" to glyph(20 + i))
            rig.settle()
            surface.request(6, if (i == 1) sel(o) else null, 227f, 227f)
        }
        val res = surface.resources(5, v, 227f, 227f, p)
        assertEquals(v, res.version)
        assertEquals(1, res.idToImageMapping.size)
        val stale = surface.resources(5, "stale", 227f, 227f, p)
        assertEquals("stale", stale.version)
        assertTrue(stale.idToImageMapping.isEmpty())
    }

    private companion object {
        const val CLIENT_TILE = -1
        /** `TestTileClient`'s remove event names no tile: id 0. */
        const val REMOVED_TILE = 0
    }
}
