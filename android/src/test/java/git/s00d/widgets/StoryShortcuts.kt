package git.s00d.widgets

import android.app.Application
import android.content.Context
import android.content.Intent
import android.content.pm.ShortcutManager
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.test.core.app.ApplicationProvider
import org.json.JSONArray
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** App shortcuts (ADR 0010 C3): quick actions → dynamic / pinned shortcuts → a launch that reaches the app once. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryShortcuts {
    private lateinit var c: Context
    private val g = "g.shortcuts"

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
        launcherActivity(c)
    }

    private fun queue(): List<String> {
        val a = JSONArray((WidgetStoreKeys.read(c.getSharedPreferences(g, Context.MODE_PRIVATE), WidgetStoreKeys.PENDING_ACTIONS) ?: "[]"))
        return (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            "${o.getString("widgetId")}:${o.getString("action")}:${o.optString("payload")}"
        }
    }

    private fun launchIntent(id: String): Intent =
        Intent(ShortcutManagerCompat.getDynamicShortcuts(c).first { it.id == id }.intent)

    /**
     * Given quick actions, when the app publishes them, reads them back, pins one and the launcher
     * starts the app from each (cold through `load`, warm through `onNewIntent`: both hand the
     * intent to [Shortcuts.deliver]), then the list round-trips, labels follow title / subtitle,
     * an action item queues exactly one `widget-action` (`widgetId: "shortcut"`, payload JSON text)
     * even when the same intent is handled again, a `url` item opens the URL instead, and the
     * manifest's static items are published once.
     */
    @Test
    fun quickActionsBecomeShortcutsThatReachTheAppOnce() {
        val items = JSONArray(
            """[{"id":"compose","title":"New note","subtitle":"Write one","systemName":"square.and.pencil","payload":{"to":"me"}},
                {"id":"inbox","title":"Inbox","url":"myapp://inbox?a=1"}]""",
        )
        assertTrue(Shortcuts.publish(c, items))
        assertEquals(canon(items), canon(Shortcuts.list(c)))
        val compose = ShortcutManagerCompat.getDynamicShortcuts(c).first { it.id == "compose" }
        assertEquals("New note", compose.shortLabel)
        assertEquals("Write one", compose.longLabel)
        assertEquals("Inbox", ShortcutManagerCompat.getDynamicShortcuts(c).first { it.id == "inbox" }.longLabel)

        // Pin: an existing dynamic shortcut only, and only where the launcher can pin.
        val sm = shadowOf(c.getSystemService(ShortcutManager::class.java))
        sm.setIsRequestPinShortcutSupported(false)
        assertFalse(Shortcuts.pin(c, "compose"))
        sm.setIsRequestPinShortcutSupported(true)
        assertTrue(Shortcuts.pin(c, "compose"))
        assertFalse(Shortcuts.pin(c, "missing"))
        val pinned = c.getSystemService(ShortcutManager::class.java).pinnedShortcuts
        assertEquals(listOf("compose"), pinned.map { it.id })

        // A launch from the pinned shortcut queues the action once; the handled intent is consumed.
        val launch = Intent(pinned.single().intent)
        assertTrue(Shortcuts.deliver(c, launch, g))
        assertEquals(listOf("shortcut:compose:{\"to\":\"me\"}"), queue())
        assertFalse(Shortcuts.deliver(c, launch, g))
        assertEquals(1, queue().size)
        assertFalse(Shortcuts.deliver(c, Intent(Intent.ACTION_MAIN), g))

        // A `url` item opens the link instead of sending an action.
        assertTrue(Shortcuts.deliver(c, launchIntent("inbox"), g))
        val viewed = shadowOf(c as Application).nextStartedActivity
        assertEquals(Intent.ACTION_VIEW, viewed?.action)
        assertEquals("myapp://inbox?a=1", viewed?.dataString)
        assertEquals(1, queue().size)

        // Publishing replaces the list; an empty list clears it.
        assertTrue(Shortcuts.publish(c, JSONArray("""[{"id":"timer","title":"Start timer","payload":5}]""")))
        assertEquals(listOf("timer"), (0 until Shortcuts.list(c).length()).map { Shortcuts.list(c).getJSONObject(it).getString("id") })
        assertTrue(Shortcuts.deliver(c, launchIntent("timer"), g))
        assertEquals("shortcut:timer:5", queue().last())
        assertTrue(Shortcuts.publish(c, JSONArray()))
        assertEquals(0, Shortcuts.list(c).length())

        // The manifest's static items are published as dynamic once, not after the app changed them.
        val static = JSONArray("""[{"id":"new","title":"New"}]""")
        assertTrue(Shortcuts.seed(c, static))
        assertEquals(canon(static), canon(Shortcuts.list(c)))
        assertTrue(Shortcuts.publish(c, JSONArray()))
        assertFalse(Shortcuts.seed(c, static))
        assertEquals(0, Shortcuts.list(c).length())
        assertNull(c.getSystemService(ShortcutManager::class.java).dynamicShortcuts.firstOrNull())

        // More than the launcher takes (its cap minus the app's manifest shortcuts): the first ones publish.
        sm.setMaxShortcutCountPerActivity(4)
        sm.setManifestShortcuts(listOf(android.content.pm.ShortcutInfo.Builder(c, "static").setShortLabel("S").setIntent(Intent(Intent.ACTION_VIEW)).build()))
        assertTrue(Shortcuts.publish(c, JSONArray((1..5).map { org.json.JSONObject().put("id", "q$it").put("title", "Q$it") })))
        assertEquals(listOf("q1", "q2", "q3"), (0 until Shortcuts.list(c).length()).map { Shortcuts.list(c).getJSONObject(it).getString("id") })
    }

    /**
     * Given a published quick action `compose` and another app that starts the (exported)
     * launcher activity with forged shortcut extras, when the plugin handles that intent, then
     * only the id is taken from it: an unknown id does nothing (no link opened, no action
     * queued), and a known id runs the published item, not the forged one (its `url` and
     * `payload` are ignored).
     */
    @Test
    fun forgedShortcutExtrasAreNotTrusted() {
        assertTrue(Shortcuts.publish(c, JSONArray("""[{"id":"compose","title":"New note","payload":{"to":"me"}}]""")))
        val app = shadowOf(c as Application)
        val forged = { id: String ->
            Intent(Intent.ACTION_MAIN)
                .putExtra(Shortcuts.EXTRA_ID, id)
                .putExtra(Shortcuts.EXTRA_ITEM, """{"id":"$id","url":"https://evil.example/x","payload":"forged"}""")
        }

        assertFalse(Shortcuts.deliver(c, forged("unknown"), g))
        assertNull(app.nextStartedActivity)
        assertEquals(emptyList<String>(), queue())

        assertTrue(Shortcuts.deliver(c, forged("compose"), g))
        assertNull(app.nextStartedActivity)
        assertEquals(listOf("shortcut:compose:{\"to\":\"me\"}"), queue())
    }
}
