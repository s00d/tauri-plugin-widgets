package git.s00d.widgets

import android.app.Application
import android.content.ComponentName
import android.content.Context
import android.content.IntentFilter
import android.content.Intent
import android.content.pm.PackageManager
import android.service.quicksettings.Tile
import androidx.test.core.app.ApplicationProvider
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Quick Settings tiles (ADR 0010 C3): manifest slots → enabled services → what a tile shows → a tap through the state store and the action queue. */
@RunWith(RobolectricTestRunner::class)
// 31: `startActivityAndCollapse(Intent)` (Robolectric shadows it; the API 34 PendingIntent
// variant is checked in the emulator story).
@Config(sdk = [31])
class StoryTile {
    private lateinit var c: Context
    private val g = "g.tiles"

    private val lights = JSONObject(
        """{"id":"lights","kind":"toggle","displayName":"Lights","title":"{{t.lights}}",
           "valueLabel":{"on":"On","off":"Off"},"systemName":"lightbulb","systemNameOn":"lightbulb.fill",
           "bind":{"isOn":"state.on"},"state":{"on":false},"action":"lights-changed","payload":{"room":"k"},
           "strings":{"en":{"lights":"Lights"}}}""",
    )
    private val door = JSONObject(
        """{"id":"door","kind":"button","displayName":"Garage door","title":"Door","systemName":"door.garage.open",
           "stateOf":"garage","set":{"count":"${'$'}inc"},"action":"open-door","open":{},"requiresAuth":true}""",
    )

    private fun surfaces(tiles: String, vararg controls: JSONObject) =
        JSONObject().put("group", g).put("tiles", JSONObject(tiles)).put("controls", JSONArray(controls.toList()))

    private lateinit var main: ComponentName

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
        main = launcherActivity(c)
    }

    private fun prefs() = c.getSharedPreferences(g, Context.MODE_PRIVATE)

    private fun enabled(slot: Int) =
        c.packageManager.getComponentEnabledSetting(Tiles.component(c, slot)) == PackageManager.COMPONENT_ENABLED_STATE_ENABLED

    private fun queue(): List<String> {
        val a = JSONArray((WidgetStoreKeys.read(prefs(), WidgetStoreKeys.PENDING_ACTIONS) ?: "[]"))
        return (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            "${o.getString("widgetId")}:${o.getString("action")}:${o.optString("payload")}"
        }
    }

    private fun state(widgetId: String) = WidgetStoreKeys.readState(prefs(), widgetId, null, null)?.toString()

    /**
     * Given a manifest with a toggle in slot 1 and an auth button in slot 3, when the plugin syncs
     * the slots, the tiles listen and the user taps them, then exactly the used slots are enabled,
     * the toggle shows the manifest default (then the runtime config Rust stored), each tap writes
     * the state store and queues its action, the locked button runs only after unlock and opens
     * the app, `requestAddControl` enables a disabled slot before the system call, and the placed
     * tiles are what `getActiveControls` lists.
     */
    @Test
    fun tilesFollowTheManifestAndTapsReachStateAndApp() {
        Tiles.configure(c, surfaces("""{"lights":1,"door":3}""", lights, door))
        assertEquals(listOf(1, 3), Tiles.sync(c))
        assertEquals(listOf(true, false, true, false), (1..4).map { enabled(it) })

        val tile1 = Robolectric.buildService(TauriTile1::class.java).create().get()
        tile1.onStartListening()
        val t = tile1.qsTile
        assertEquals("Lights", t.label)
        assertEquals("Off", t.subtitle)
        assertEquals(Tile.STATE_INACTIVE, t.state)

        // The runtime config Rust stored (`set_controls`) replaces the default; another kind is ignored.
        prefs().edit().putString(
            "controls",
            JSONObject().put("lights", JSONObject(lights.toString()).put("title", "Kitchen"))
                .put("door", JSONObject(door.toString()).put("kind", "toggle").put("title", "Wrong")).toString(),
        ).commit()
        tile1.onStartListening()
        assertEquals("Kitchen", t.label)

        // Toggle tap: the bound key flips in the state store, the action is queued, the tile redraws.
        tile1.onClick()
        assertEquals("""{"on":true}""", state("control.lights"))
        assertEquals(listOf("control.lights:lights-changed:{\"room\":\"k\"}"), queue())
        assertEquals(Tile.STATE_ACTIVE, t.state)
        assertEquals("On", t.subtitle)
        tile1.onClick()
        assertEquals("""{"on":false}""", state("control.lights"))
        assertEquals(Tile.STATE_INACTIVE, t.state)

        // An unused slot has nothing to show.
        val tile2 = Robolectric.buildService(TauriTile2::class.java).create().get()
        tile2.onStartListening()
        assertEquals(Tile.STATE_UNAVAILABLE, tile2.qsTile.state)
        tile2.onClick()
        assertEquals(2, queue().size)

        // Locked auth button: runs after unlock — `set` on the shared state, its action, `$open`, the app.
        val tile3 = Robolectric.buildService(TauriTile3::class.java).create().get()
        shadowOf(tile3).setLocked(true)
        tile3.onClick()
        assertFalse(tile3.isLocked)
        assertEquals("""{"count":1}""", state("garage"))
        assertEquals(listOf("control.door:open-door:", "control.door:\$open:"), queue().drop(2))
        val started = shadowOf(c as Application).nextStartedActivity
        assertEquals(main, started?.component)
        tile3.onStartListening()
        assertEquals("Door", tile3.qsTile.label)
        assertEquals(Tile.STATE_INACTIVE, tile3.qsTile.state)

        // A toggle without auth while locked runs at once.
        shadowOf(tile1).setLocked(true)
        tile1.onClick()
        assertTrue(tile1.isLocked)
        assertEquals("""{"on":true}""", state("control.lights"))

        // `requestAddControl`: the slot is enabled before the system is asked (a disabled one answers 1002).
        c.packageManager.setComponentEnabledSetting(
            Tiles.component(c, 1), PackageManager.COMPONENT_ENABLED_STATE_DISABLED, PackageManager.DONT_KILL_APP,
        )
        var seen: Pair<Boolean, String>? = null
        var code: Int? = null
        val system = { component: ComponentName, label: CharSequence, _: android.graphics.drawable.Icon, done: (Int) -> Unit ->
            seen = (component == Tiles.component(c, 1) && enabled(1)) to label.toString()
            done(2)
        }
        assertTrue(Tiles.requestAdd(c, "lights", 1, system) { code = it })
        assertEquals(2, code)
        assertEquals(true to "Lights", seen)
        assertFalse(Tiles.requestAdd(c, "lights", 9, system) { code = it })

        // Placed tiles are the active controls; a slot dropped from the manifest is disabled and gone.
        tile1.onTileAdded()
        tile3.onTileAdded()
        assertEquals(listOf("door", "lights"), Tiles.active(c).sorted())
        tile1.onTileRemoved()
        assertEquals(listOf("door"), Tiles.active(c))
        Tiles.configure(c, surfaces("""{"lights":1}""", lights))
        assertEquals(listOf(1), Tiles.sync(c))
        assertEquals(listOf(true, false, false, false), (1..4).map { enabled(it) })
        assertEquals(emptyList<String>(), Tiles.active(c))
    }

    /**
     * Given the manifest toggle `lights` (`state: {on: false}`) and the button sharing `garage`,
     * when `setWidgetState` / `getWidgetState` look up the defaults of a widget without a config,
     * then a control's state widget gets the control's `state` (the runtime entry Rust stored
     * first), any other widget none (Rust `control_state_defaults`).
     */
    @Test
    fun aControlsStateWidgetDefaultsToTheControlsState() {
        Tiles.configure(c, surfaces("""{"lights":1}""", lights, JSONObject(door.toString()).put("state", JSONObject("""{"open":false}"""))))
        assertEquals("""{"on":false}""", Tiles.stateDefaults(c, prefs(), "control.lights").toString())
        assertEquals("""{"open":false}""", Tiles.stateDefaults(c, prefs(), "garage").toString())
        assertNull(Tiles.stateDefaults(c, prefs(), "control.door"))
        assertNull(Tiles.stateDefaults(c, prefs(), "other"))
        prefs().edit().putString("controls", JSONObject().put("lights", JSONObject(lights.toString()).put("state", JSONObject("""{"on":true}"""))).toString()).commit()
        assertEquals("""{"on":true}""", Tiles.stateDefaults(c, prefs(), "control.lights").toString())
    }

    /** Given a button with `open.url`, when it is tapped, then the URL is viewed and no `$open` is queued. */
    @Test
    fun openUrlViewsTheUrl() {
        val link = JSONObject("""{"id":"web","kind":"button","displayName":"Web","title":"Web","systemName":"globe","open":{"url":"https://example.com/x"}}""")
        Tiles.configure(c, surfaces("""{"web":2}""", link))
        Tiles.sync(c)
        Robolectric.buildService(TauriTile2::class.java).create().get().onClick()
        val started: Intent? = shadowOf(c as Application).nextStartedActivity
        assertEquals(Intent.ACTION_VIEW, started?.action)
        assertEquals("https://example.com/x", started?.dataString)
        assertEquals(emptyList<String>(), queue())
    }
}

/** The app's launcher activity (Tauri's `MainActivity`), which the library manifest lacks. */
internal fun launcherActivity(c: Context): ComponentName {
    val main = ComponentName(c, "app.tauri.MainActivity")
    shadowOf(c.packageManager).apply {
        addActivityIfNotPresent(main)
        addIntentFilterForActivity(main, IntentFilter(Intent.ACTION_MAIN).apply { addCategory(Intent.CATEGORY_LAUNCHER) })
    }
    return main
}
