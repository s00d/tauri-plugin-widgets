package git.s00d.widgets

import android.app.Activity
import android.content.Intent
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import android.widget.ScrollView
import android.widget.TextView
import androidx.concurrent.futures.CallbackToFutureAdapter
import androidx.wear.tiles.TileService
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import git.s00d.widgets.wear.ComplicationSurface
import git.s00d.widgets.wear.PlacementPickerActivity
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.ProtoLayoutRender
import git.s00d.widgets.wear.TauriTileService
import git.s00d.widgets.wear.TauriWatchActivity
import git.s00d.widgets.wear.TileSurface
import git.s00d.widgets.wear.WatchApp
import git.s00d.widgets.wear.WatchLinks
import git.s00d.widgets.wear.WatchRuntime
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.time.Duration
import java.time.Instant

/** The watch app and the placement picker (ADR 0014 §5.1, §5.4, §5.5) over the watch runtime and a fake phone. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w227dp-h227dp-round-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StoryWatchApp {
    private val a = "group.e2e.a"
    private val b = "group.e2e.b"
    private val toggle = """{"version":1,"small":{"type":"vstack","children":[{"type":"text","content":"lamp {{state.on}}"},""" +
        """{"type":"toggle","label":"Lamp","isOn":"{{state.on}}","set":{"on":"${'$'}toggle"}}]},"state":{"on":false}}"""
    private fun textConfig(s: String) = """{"version":1,"small":{"type":"text","content":"$s"}}"""

    private lateinit var rig: WearRig
    private val updates = mutableListOf<Class<out TileService>>()
    private val opened = mutableListOf<String>()
    private val seams = Triple(WatchRuntime.updater, WatchRuntime.complicationUpdater, WatchLinks.opener)

    @Before
    fun setUp() {
        rig = WearRig("w")
        val r = WatchRuntime.start(rig.ctx, rig.net.link("w"), rig.execs.getValue("w"), rig.clock::now) { rig.logs += "w: $it" }
        rig.useWatch("w", r.mirror)
        WatchRuntime.updater = { _, k -> updates += k }
        WatchRuntime.complicationUpdater = { _, _ -> }
    }

    @After
    fun tearDown() {
        WatchRuntime.updater = seams.first
        WatchRuntime.complicationUpdater = seams.second
        WatchLinks.opener = seams.third
    }

    private fun idle() = shadowOf(Looper.getMainLooper()).idle()

    private fun mirrored(vararg configs: Pair<String, Pair<String, String>>) {
        configs.forEach { (g, kv) -> rig.write(g, "config:${kv.first}" to kv.second) }
        rig.settle()
    }

    private fun app(intent: Intent = Intent()): TauriWatchActivity {
        val act = Robolectric.buildActivity(TauriWatchActivity::class.java, intent.setClassName(rig.ctx, WatchApp.WATCH_ACTIVITY)).setup().get()
        idle()
        return act
    }

    private fun texts(v: View): List<String> = when (v) {
        is TextView -> listOf(v.text.toString())
        is ViewGroup -> (0 until v.childCount).flatMap { texts(v.getChildAt(it)) }
        else -> emptyList()
    }

    private fun clickables(v: View): List<View> =
        (if (v.isClickable) listOf(v) else emptyList()) + ((v as? ViewGroup)?.let { g -> (0 until g.childCount).flatMap { clickables(g.getChildAt(it)) } } ?: emptyList())

    private fun screen(act: Activity) = texts(act.window.decorView)

    /** Given placements in two groups, when the app opens, then every placement has a drawn row, in placement order. */
    @Test
    fun listsEveryPlacement() {
        mirrored(a to ("w1" to textConfig("one")), a to ("w2" to textConfig("two")), b to ("w3" to textConfig("three")))
        val act = app()
        assertEquals(listOf("$a|w1", "$a|w2", "$b|w3"), act.rows.keys.toList())
        assertTrue(act.rows.values.all { it.childCount > 0 })
        val s = screen(act)
        assertTrue(s.toString(), s.containsAll(listOf("one", "two", "three")))
    }

    /** Given a list longer than a screen, when the app opens, then its row grows past the screen and holds every item (a tile draws those that fit and "+N"). */
    @Test
    fun appListHasEveryRow() {
        val items = org.json.JSONArray().apply { (0 until 14).forEach { put(org.json.JSONObject().put("text", "Item $it")) } }
        mirrored(a to ("l" to org.json.JSONObject().put("version", 1).put("small", org.json.JSONObject().put("type", "list").put("items", items)).toString()))
        val act = app()
        val row = act.rows.getValue("$a|l")
        assertTrue("row ${row.height}", row.height > act.resources.displayMetrics.widthPixels)
        val s = screen(act)
        assertTrue(s.toString(), (0 until 14).all { "Item $it" in s })
    }

    /** Given an empty mirror, when the app opens, then it says to open the phone app. */
    @Test
    fun emptyMirrorSaysOpenThePhone() {
        assertTrue(screen(app()).contains(TileSurface.NO_WIDGETS))
    }

    /** Given a drawn toggle, when it is tapped in the app, then the outbox reaches the phone once and the row redraws with the new value. */
    @Test
    fun tapGoesToThePhone() {
        mirrored(a to ("lamp" to toggle))
        val act = app()
        assertTrue(screen(act).contains("lamp false"))
        val targets = clickables(act.rows.getValue("$a|lamp"))
        assertEquals(1, targets.size)
        targets.single().performClick()
        idle()
        rig.settle()
        idle()
        val q = rig.pending(a)
        assertEquals(1, q.size)
        assertEquals("lamp", q[0].getString("widgetId"))
        assertTrue(screen(act).toString(), screen(act).contains("lamp true"))
    }

    /** Given the open app, when the phone's store changes, then the row redraws; after pause it no longer listens. */
    @Test
    fun storeChangeRedraws() {
        mirrored(a to ("w1" to textConfig("one")))
        val ctl = Robolectric.buildActivity(TauriWatchActivity::class.java, Intent().setClassName(rig.ctx, WatchApp.WATCH_ACTIVITY)).setup()
        idle()
        mirrored(a to ("w1" to textConfig("uno")))
        idle()
        assertTrue(screen(ctl.get()).contains("uno"))
        ctl.pause()
        mirrored(a to ("w1" to textConfig("eins")))
        idle()
        assertTrue(screen(ctl.get()).contains("uno"))
    }

    /** Given a static timer, when a second passes on the clock, then the app redraws it with the new value. */
    @Test
    fun timerTicksEachSecond() {
        val target = Instant.ofEpochMilli(rig.clock.ms + 3_600_000L).toString()
        mirrored(a to ("t" to """{"version":1,"small":{"type":"timer","targetDate":"$target"}}"""))
        val act = app()
        val before = screen(act)
        rig.clock.ms += 1_000L
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(TauriWatchActivity.TICK_MS))
        val after = screen(act)
        assertNotEquals(before, after)
    }

    /** Given a tile link, when the app gets its url, then the url goes to the phone opener and the app says it opened. */
    @Test
    fun linkOpensOnThePhone() {
        WatchLinks.opener = { _, uri -> opened += uri.toString(); CallbackToFutureAdapter.getFuture { it.set(null); "ok" } }
        val act = app(Intent().putExtra(ProtoLayoutRender.LINK_EXTRA, "myapp://orders/1"))
        assertEquals(listOf("myapp://orders/1"), opened)
        assertTrue(screen(act).contains(TauriWatchActivity.OPENED))
    }

    /** Given no phone takes the url, when the link is opened, then the app shows "Open on your phone" with the url. */
    @Test
    fun failedLinkShowsTheUrl() {
        WatchLinks.opener = { _, _ -> CallbackToFutureAdapter.getFuture { it.setException(IllegalStateException("no phone")); "fail" } }
        val act = app(Intent().putExtra(ProtoLayoutRender.LINK_EXTRA, "https://example.com/a"))
        assertTrue(screen(act).toString(), screen(act).contains("${TauriWatchActivity.OPEN_ON_PHONE}\nhttps://example.com/a"))
    }

    /** Given several placements, when the app is opened for the last one ("+N", a complication), then it scrolls to it. */
    @Test
    fun placementExtraScrollsToIt() {
        mirrored(a to ("w1" to textConfig("one")), a to ("w2" to textConfig("two")), a to ("w3" to textConfig("three")))
        val first = app()
        assertEquals(0, (first.window.decorView.findViewById<View>(android.R.id.content) as ViewGroup).getChildAt(0).scrollY)
        val act = app(Intent().putExtra(WatchApp.EXTRA_PLACEMENT, "$a|w3"))
        val scroll = (act.window.decorView.findViewById<View>(android.R.id.content) as ViewGroup).getChildAt(0) as ScrollView
        assertTrue("scrolled ${scroll.scrollY}", scroll.scrollY > 0)
    }

    /**
     * Given the app scrolled down, when a link arrives (a new intent, found by wear-e2e S12),
     * then the list goes back to the top, where the link's status is.
     */
    @Test
    fun linkStatusScrollsIntoView() {
        WatchLinks.opener = { _, _ -> CallbackToFutureAdapter.getFuture { it.setException(IllegalStateException("no phone")); "fail" } }
        mirrored(a to ("w1" to textConfig("one")), a to ("w2" to textConfig("two")), a to ("w3" to textConfig("three")))
        val controller = Robolectric.buildActivity(TauriWatchActivity::class.java,
            Intent().putExtra(WatchApp.EXTRA_PLACEMENT, "$a|w3").setClassName(rig.ctx, WatchApp.WATCH_ACTIVITY)).setup()
        idle()
        val act = controller.get()
        val scroll = (act.window.decorView.findViewById<View>(android.R.id.content) as ViewGroup).getChildAt(0) as ScrollView
        assertTrue("scrolled ${scroll.scrollY}", scroll.scrollY > 0)
        controller.newIntent(Intent().putExtra(ProtoLayoutRender.LINK_EXTRA, "https://example.com/b").setClassName(rig.ctx, WatchApp.WATCH_ACTIVITY))
        idle()
        assertTrue(screen(act).contains("${TauriWatchActivity.OPEN_ON_PHONE}\nhttps://example.com/b"))
        assertEquals(0, scroll.scrollY)
    }

    private fun picker(intent: Intent): PlacementPickerActivity {
        val act = Robolectric.buildActivity(PlacementPickerActivity::class.java, intent.setClassName(rig.ctx, WatchApp.PICKER_ACTIVITY)).setup().get()
        idle()
        return act
    }

    private fun pick(act: Activity, p: Placement) {
        val rows = clickables(act.window.decorView).filter { it.contentDescription == p.key() }
        assertEquals(1, rows.size)
        rows.single().performClick()
    }

    /** Given the tile's "More…", when a placement is picked, then the tile's selection is stored, tiles are asked to update and the picker returns OK. */
    @Test
    fun pickerSelectsForATile() {
        mirrored(a to ("w1" to textConfig("one")), b to ("w2" to textConfig("two")))
        val act = picker(Intent().putExtra(WatchApp.EXTRA_SURFACE, TileSurface.SURFACE).putExtra(WatchApp.EXTRA_ID, 5))
        assertTrue(screen(act).contains(PlacementPickerActivity.TITLE))
        pick(act, Placement(b, "w2", null))
        assertEquals(Placement(b, "w2", null), WatchRuntime.get(rig.ctx)!!.mirror.selection(TileSurface.SURFACE, 5))
        assertTrue(updates.contains(TauriTileService::class.java))
        assertEquals(Activity.RESULT_OK, shadowOf(act).resultCode)
        assertTrue(act.isFinishing)
    }

    /** Given a face's config action for a complication slot, when a placement is picked, then the slot's selection is stored. */
    @Test
    fun pickerSelectsForAComplication() {
        mirrored(a to ("w1" to textConfig("one")), b to ("w2" to textConfig("two")))
        val act = picker(Intent(PlacementPickerActivity.ACTION_PICK).putExtra(ComplicationDataSourceService.EXTRA_CONFIG_COMPLICATION_ID, 3))
        pick(act, Placement(a, "w1", null))
        assertEquals(Placement(a, "w1", null), WatchRuntime.get(rig.ctx)!!.mirror.selection(ComplicationSurface.SURFACE, 3))
        assertEquals(Activity.RESULT_OK, shadowOf(act).resultCode)
    }

    /** Given no surface id or no widgets, when the picker opens, then it says to open the phone app and returns cancelled. */
    @Test
    fun pickerWithoutTargetCancels() {
        mirrored(a to ("w1" to textConfig("one")))
        val noId = picker(Intent())
        assertTrue(screen(noId).contains(TileSurface.NO_WIDGETS))
        assertEquals(Activity.RESULT_CANCELED, shadowOf(noId).resultCode)
    }
}
