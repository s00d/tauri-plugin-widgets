package git.s00d.widgets

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import app.tauri.plugin.Invoke
import com.fasterxml.jackson.databind.ObjectMapper
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.util.concurrent.LinkedBlockingQueue

/** The plugin bridge as Tauri calls it: commands on its `io` queue, each answered once. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryBridgeCommands {
    private lateinit var c: Context
    private lateinit var plugin: WidgetBridgePlugin

    /** `(invoke id, ok, body)` of every answer, in the order the plugin sent them. */
    private val answers = LinkedBlockingQueue<Triple<Long, Boolean, String>>()
    private var next = 0L

    @Before
    fun setUp() {
        c = org.robolectric.RuntimeEnvironment.getApplication()
        shadowOf(c as android.app.Application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
        launcherActivity(c)
        plugin = WidgetBridgePlugin(Robolectric.buildActivity(Activity::class.java).get())
    }

    /** A Tauri invoke: callback `2·id` resolves, `2·id + 1` rejects. */
    private fun invoke(args: String): Invoke {
        val id = next++
        return Invoke(id, "cmd", id * 2, id * 2 + 1, { cb, data -> answers.put(Triple(cb / 2, cb % 2 == 0L, data)) }, args, ObjectMapper())
    }

    /** Run [send] with a fresh invoke, then one more io command; the answers up to that one's, by invoke id. */
    private fun call(args: String, send: (Invoke) -> Unit): Map<Long, Pair<Boolean, String>> {
        val first = invoke(args)
        send(first)
        // The io queue is one thread in order: once this answer is in, [first] has finished.
        val fence = invoke("{}")
        plugin.listActivities(fence)
        val got = mutableMapOf<Long, Pair<Boolean, String>>()
        while (fence.id !in got) answers.take().let { (id, ok, body) -> got[id] = ok to body }
        return got.filterKeys { it != fence.id }.also { assertEquals("one answer", setOf(first.id), it.keys) }
    }

    /**
     * Given the bridge, when io commands get arguments that make their body throw, then each is
     * rejected (not left unanswered); when `endActivity` carries final content, `dismissAfterMs`
     * and `dismissalPolicy`, then the final content shows for that long and the activity is over.
     */
    @Test
    fun ioCommandsAlwaysAnswerAndEndCarriesFinalContent() {
        assertFalse(call("""{"items":[1]}""", plugin::setQuickActions).values.single().first)

        val start = call("""{"content":{"id":"e","title":"Live"},"group":"g"}""", plugin::startActivity)
        assertTrue(start.values.single().first)
        val end = call("""{"id":"e","dismissAfterMs":5000,"content":{"id":"e","title":"Done"},"dismissalPolicy":null}""", plugin::endActivity)
        assertEquals(true, JSONObject(end.values.single().second).getBoolean("ended"))
        val n = shadowOf(c.getSystemService(NotificationManager::class.java)).getNotification(ActivityNotifications.notificationId(c, "e"))!!
        assertEquals("Done", n.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString())
        assertEquals(5000L, n.timeoutAfter)
        assertFalse(ActivityNotifications.isActive(c, "e"))

        val gone = call("""{"id":"e","dismissalPolicy":"immediate"}""", plugin::endActivity)
        assertEquals(false, JSONObject(gone.values.single().second).getBoolean("ended"))
    }

    /**
     * Given widget redraws that have not run yet (held, like the launcher's recompositions of
     * 55-200 ms each on a slow phone), when the app reloads and then sets a config twice, then
     * every command answers with the store already written, and the redraws wait as one
     * pending batch (each widget once, with its latest config) that runs on its own queue.
     */
    @Test
    fun commandsDoNotWaitForTheRedraw() {
        val held = LinkedBlockingQueue<Runnable>()
        val before = WidgetRedraw.executor
        WidgetRedraw.executor = java.util.concurrent.Executor { held.put(it) }
        try {
            assertTrue(call("{}", plugin::reloadAllTimelines).values.single().first)
            for (n in 1..2) {
                val cfg = JSONObject().put("small", JSONObject().put("type", "text").put("content", "v$n")).toString()
                val args = JSONObject().put("group", "g").put("widgetId", "w").put("config", cfg).toString()
                assertTrue(call(args, plugin::setWidgetConfig).values.single().first)
            }
            val prefs = c.getSharedPreferences(WidgetSanitizer.sanitizeGroup("g", c.packageName), Context.MODE_PRIVATE)
            assertTrue("stored before any redraw", prefs.getString(WidgetStoreKeys.configKey("w"), null)!!.contains("v2"))
            assertEquals("one pending batch", 1, held.size)
            held.take().run()
            assertEquals("nothing left to redraw", 0, held.size)
        } finally {
            WidgetRedraw.executor = before
            while (held.isNotEmpty()) held.take().run()
        }
    }
}
