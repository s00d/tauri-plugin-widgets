package git.s00d.widgets

import android.content.Context
import androidx.glance.action.actionParametersOf
import androidx.glance.appwidget.AppWidgetId
import androidx.test.core.app.ApplicationProvider
import androidx.glance.GlanceId
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Contract v3 local state: placement → `set` taps → render, layered over widget state and defaults. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryWidgetState {
    private lateinit var c: Context

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
    }

    private fun prefs(g: String) = c.getSharedPreferences(g, Context.MODE_PRIVATE)

    private val layout = """{"state":{"done":false,"count":5},"small":{"type":"vstack","children":[
        {"type":"text","content":"{{state.count}}|{{state.label}}|{{instance}}"},
        {"type":"toggle","bind":{"isOn":"state.done"}},
        {"type":"text","content":"done!","when":{"path":"state.done"}}
    ]}}"""

    /** What the placement shows: the widget pipeline (placement → stored state → resolve). */
    private fun shown(appWidgetId: Int): String {
        val p = Placement.read(c, appWidgetId)
        val cfg = JSONObject(p.configRaw!!)
        val st = WidgetStoreKeys.readState(prefs(p.group), p.widgetId, p.instance, cfg.opt("state"))
        val kids = Resolve.resolve(cfg, Resolve.Context(0, "en", p.instance, state = st))
            .getJSONObject("small").getJSONArray("children")
        val toggle = kids.getJSONObject(1)
        return kids.getJSONObject(0).getString("content") + "|" + toggle.opt("isOn") + "|" + kids.length()
    }

    /** Redraws the taps asked for: appWidgetId to stateChanged (Glance's own redraw needs its threads). */
    private val redraws = java.util.concurrent.ConcurrentLinkedQueue<Pair<Int, Boolean>>()
    private val recordRedraw: suspend (Context, GlanceId, Boolean) -> Unit =
        { _, id, changed -> redraws += (id as AppWidgetId).appWidgetId to changed }

    private suspend fun tap(appWidgetId: Int, set: String, action: String = "") =
        WidgetActionCallback(redraw = recordRedraw).onAction(
            c, AppWidgetId(appWidgetId),
            actionParametersOf(ACTION_KEY to action, PAYLOAD_KEY to "", URL_KEY to "", SET_KEY to set),
        )

    private fun queued(group: String) = JSONArray(prefs(group).getString(WidgetStoreKeys.PENDING_ACTIONS, "[]")).length()

    /** Given a placed widget with `config.state`, when `set` taps, widget writes, an instance pick and clears happen, then each render shows the merged state layers. */
    @Test
    fun placedWidgetTapsThroughStateLayers() = runOnScheduler {
        val g = "g.tap"
        val p = prefs(g)
        // Placed: the placement id is the appWidgetId until a configured instance is picked.
        WidgetStoreKeys.bindInstance(c, 42, "todo", g)
        WidgetStoreKeys.bindInstance(c, 43, "todo", g)
        p.edit().putString("config:todo", layout).commit()
        assertEquals("42", WidgetStoreKeys.placementInstance(c, 42))
        assertNull(WidgetStoreKeys.placementInstance(c, -1))
        assertEquals("0", WidgetStoreKeys.placementInstance(c, 0))
        WidgetStoreKeys.setPlacementInstance(c, -1, "x")
        WidgetStoreKeys.setPlacementInstance(c, 42, "")
        assertEquals("42", WidgetStoreKeys.placementInstance(c, 42))
        assertNull(WidgetStoreKeys.metaPrefs(c).getString(WidgetStoreKeys.INSTANCE_CHOICE_PREFIX + "-1", null))
        WidgetStoreKeys.setPlacementInstance(c, 0, "zero")
        assertEquals("zero", WidgetStoreKeys.placementInstance(c, 0))

        // Nothing stored: `config.state` defaults (`when` false drops the third child).
        assertEquals("""{"done":false,"count":5}""", WidgetStoreKeys.readState(p, "todo", "42", JSONObject("""{"done":false,"count":5}""")).toString())
        assertNull(WidgetStoreKeys.readState(p, "todo", "42", null))
        assertEquals("5||42|false|2", shown(42))

        // A tap with `set` + action: placement state written, action queued, render follows.
        tap(42, """{"done":"${'$'}toggle","count":"${'$'}dec"}""", action = "tapped")
        assertEquals("""{"done":true,"count":4}""", p.getString("state:todo#42", null))
        assertEquals(1, queued(g))
        // The action names the placement it wrote, so the app can answer into the same scope
        // (`setWidgetState(…, { instance })`); a widget-wide answer cannot clear these keys.
        assertEquals("42", JSONArray(p.getString(WidgetStoreKeys.PENDING_ACTIONS, "[]")).getJSONObject(0).optString("instance"))
        assertEquals("4||42|true|3", shown(42))
        // `set` only: state flips back, nothing queued.
        tap(42, """{"done":"${'$'}toggle"}""")
        assertEquals("4||42|false|2", shown(42))
        assertEquals(1, queued(g))
        // Not an object: ignored.
        tap(42, "[1]")
        assertEquals("""{"done":false,"count":4}""", p.getString("state:todo#42", null))
        // Every tap redraws; only the ones that wrote state bump Glance's state.
        assertEquals(listOf(42 to true, 42 to true, 42 to false), redraws.toList())

        // Widget layer: the placement's own keys still win; the sibling sees the widget layer.
        WidgetStoreKeys.writeState(p, "todo", null, JSONObject("""{"count":100,"label":"W"}"""))
        assertEquals("4|W|42|false|2", shown(42))
        assertEquals("100|W|43|false|2", shown(43))
        tap(43, """{"count":"${'$'}inc","done":"${'$'}toggle"}""")
        assertEquals("101|W|43|true|3", shown(43))

        // Configured instance: a new scope over the same widget layer.
        WidgetStoreKeys.setPlacementInstance(c, 42, "home")
        assertEquals("100|W|home|false|2", shown(42))
        tap(42, """{"count":"${'$'}inc"}""")
        tap(42, """{"label":"H"}""")
        assertEquals("""{"count":101,"label":"H"}""", p.getString("state:todo#home", null))
        // Replace stores exactly the object; a plain write merges.
        WidgetStoreKeys.writeState(p, "todo", "home", JSONObject("""{"z":1}"""), replace = true)
        assertEquals("""{"z":1}""", p.getString("state:todo#home", null))
        assertEquals("""{"z":1,"y":2}""", WidgetStoreKeys.writeState(p, "todo", "home", JSONObject("""{"y":2}""")).toString())
        assertEquals("100|W|home|false|2", shown(42))

        // Clear placement, then widget: back to defaults.
        WidgetStoreKeys.clearState(p, "todo", "home")
        assertNull(p.getString("state:todo#home", null))
        WidgetStoreKeys.clearState(p, "todo", null)
        assertEquals("5||home|false|2", shown(42))
        // Placement removed: the choice goes, the appWidgetId scope (still stored) comes back.
        WidgetStoreKeys.clearInstance(c, 42)
        WidgetStoreKeys.bindInstance(c, 42, "todo", g)
        assertEquals("4||42|false|2", shown(42))
    }

    /** Given a placed counter, when taps and the app's `setWidgetState({patch:{n:"$inc"}})` run together (2 threads × 300, started by a barrier), then every increment lands: 600. */
    @Test
    fun concurrentTapAndPluginIncrementsAllLand() {
        val g = "g.race"
        val p = prefs(g)
        WidgetStoreKeys.bindInstance(c, 61, "ctr", g)
        p.edit().putString("config:ctr", """{"state":{"n":0}}""").commit()
        val inc = JSONObject("""{"n":"${'$'}inc"}""")
        val start = java.util.concurrent.CyclicBarrier(2)
        val errors = java.util.concurrent.ConcurrentLinkedQueue<Throwable>()
        val threads = listOf<() -> Unit>(
            // The tap path: placement → `set` → the shared locked write.
            { runOnScheduler { repeat(300) { tap(61, inc.toString()) } } },
            // The plugin path for the same placement scope.
            { repeat(300) { WidgetStoreKeys.applySetLocked(p, "ctr", "61", JSONObject("""{"n":0}"""), inc) } },
        ).map { body -> Thread { runCatching { start.await(); body() }.onFailure { errors.add(it) } }.also { it.start() } }
        threads.forEach { it.join() }
        errors.firstOrNull()?.let { throw it }
        assertEquals(600L, (WidgetStoreKeys.readState(p, "ctr", "61", null) as JSONObject).getLong("n"))
    }

    /** Given a tap paused between its read and its write, when the app's patch runs meanwhile, then the app's patch waits and both increments land. */
    @Test
    fun tapAndPluginSetInterleavedLoseNothing() {
        val p = prefs("g.race2")
        val inc = JSONObject("""{"n":"${'$'}inc"}""")
        StateRace.run(
            p,
            first = { parked -> WidgetStoreKeys.applySetLocked(parked, "ctr", "1", null, inc) },
            second = { WidgetStoreKeys.applySetLocked(p, "ctr", "1", null, inc) },
        )
        assertEquals("""{"n":2}""", p.getString("state:ctr#1", null))
    }

    /** Given current state of every type, when `set` operators apply, then numbers keep their type and non-numbers count from 0. */
    @Test
    fun setOperatorsKeepNumberTypes() {
        val cur = JSONObject("""{"on":true,"n":2,"f":1.5,"s":"x","s2":"str"}""").put("l", 5_000_000_000L)
        val out = WidgetStoreKeys.applySet(
            cur,
            JSONObject("""{"on":"${'$'}toggle","off":"${'$'}toggle","s2":"${'$'}toggle","n":"${'$'}inc","m":"${'$'}dec","f":"${'$'}inc","l":"${'$'}dec","s":"${'$'}inc","v":"y","o":{"k":1},"z":null}"""),
        )
        assertEquals(false, out.get("on"))
        assertEquals(true, out.get("off"))
        assertEquals(true, out.get("s2"))
        assertEquals(3L, out.get("n"))
        assertEquals(-1L, out.get("m"))
        assertEquals(2.5, out.get("f"))
        assertEquals(4_999_999_999L, out.get("l"))
        // Not a number: counts from 0.
        assertEquals(1L, out.get("s"))
        assertEquals("y", out.get("v"))
        assertEquals(1, out.getJSONObject("o").getInt("k"))
        assertEquals(JSONObject.NULL, out.get("z"))
        // No current state, or a non-object one.
        for (none in listOf(null, 5, "x")) {
            val r = WidgetStoreKeys.applySet(none, JSONObject("""{"n":"${'$'}inc","b":"${'$'}toggle"}"""))
            assertEquals(1L, r.get("n"))
            assertEquals(true, r.get("b"))
        }
    }

    /** Given a calculator key drawn once, when the receiver handles two taps of that same drawn key before any redraw, then the second builds on the first (`{{state.…}}` fills at the tap) and each action carries the state right before its tap. */
    @Test
    fun secondTapBeforeRedrawBuildsOnTheFirst() = runOnScheduler {
        val g = "g.chain"
        WidgetStoreKeys.bindInstance(c, 71, "calc", g)
        prefs(g).edit().putString(
            "config:calc",
            """{"state":{"d":""},"small":{"type":"button","label":"1","set":{"d":"{{state.d}}1"},"action":"key|{{state.d}}","payload":"{{state.d}}"}}""",
        ).commit()
        // Drawn once: what the renderer hands the tap callback (RenderInteractive `actionFor`).
        val p = Placement.read(c, 71)
        val cfg = JSONObject(p.configRaw!!)
        val st = WidgetStoreKeys.readState(prefs(g), p.widgetId, p.instance, cfg.opt("state"))
        val key = Resolve.resolve(cfg, Resolve.Context(0, "en", p.instance, state = st)).getJSONObject("small")
        val params = actionParametersOf(
            ACTION_KEY to key.getString("action"), PAYLOAD_KEY to key.getString("payload"),
            URL_KEY to "", SET_KEY to key.getJSONObject("set").toString(),
        )
        repeat(2) { WidgetActionCallback(redraw = recordRedraw).onAction(c, AppWidgetId(71), params) }
        assertEquals("""{"d":"11"}""", prefs(g).getString("state:calc#71", null))
        val q = JSONArray(prefs(g).getString(WidgetStoreKeys.PENDING_ACTIONS, "[]"))
        assertEquals(listOf("key|", "key|1"), (0 until q.length()).map { q.getJSONObject(it).getString("action") })
        assertEquals(listOf("", "1"), (0 until q.length()).map { q.getJSONObject(it).optString("payload") })
    }

    /** Given a placement drawn from the bundled default (no stored config), when a `set` tap increments a key, then the bundled config's `state` default is the base (ADR 0008 §1). */
    @Test
    fun tapOnABundledDefaultStartsFromItsStateDefaults() = runOnScheduler {
        WidgetStoreKeys.bindInstance(c, 91, "bw", "g.btap")
        val bundle = """{"widgets":{"bw":{"state":{"n":5},"small":{"type":"text","content":"{{state.n}}"}}}}""".toByteArray()
        WidgetActionCallback({ bundle }, recordRedraw).onAction(
            c, AppWidgetId(91),
            actionParametersOf(ACTION_KEY to "", PAYLOAD_KEY to "", URL_KEY to "", SET_KEY to """{"n":"${'$'}inc"}"""),
        )
        val p = Placement.read(c, 91, bundle)
        val st = WidgetStoreKeys.readState(prefs(p.group), p.widgetId, p.instance, JSONObject(p.configRaw!!).opt("state"))
        assertEquals(6, (st as JSONObject).getInt("n"))
        assertEquals(listOf(91 to true), redraws.toList())
    }
}
