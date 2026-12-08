package git.s00d.widgets

import android.Manifest
import android.app.Activity
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import app.tauri.plugin.Invoke
import com.fasterxml.jackson.databind.ObjectMapper
import git.s00d.widgets.wear.WearHooks
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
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
        val n = shadowOf(c.getSystemService(NotificationManager::class.java)).getNotification(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, "e"))!!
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
            assertTrue("stored before any redraw", WidgetStoreKeys.read(prefs, WidgetStoreKeys.configKey("w"))!!.contains("v2"))
            assertEquals("one pending batch", 1, held.size)
            held.take().run()
            assertEquals("nothing left to redraw", 0, held.size)
        } finally {
            WidgetRedraw.executor = before
            while (held.isNotEmpty()) held.take().run()
        }
    }

    /**
     * Given redraws of widgets a and b queued, when a's redraw asks for b again (new work)
     * before b ran, then b runs once, with the new work: a re-request replaces the queued one.
     */
    @Test
    fun reRequestDuringABatchReplacesTheQueuedJob() {
        val held = LinkedBlockingQueue<Runnable>()
        val before = WidgetRedraw.executor
        WidgetRedraw.executor = java.util.concurrent.Executor { held.put(it) }
        val ran = mutableListOf<String>()
        try {
            WidgetRedraw.request("a") { ran += "a"; WidgetRedraw.request("b") { ran += "b-new" } }
            WidgetRedraw.request("b") { ran += "b-old" }
            held.take().run()
            assertEquals(listOf("a", "b-new"), ran)
            assertEquals("nothing left to redraw", 0, held.size)
        } finally {
            WidgetRedraw.executor = before
            while (held.isNotEmpty()) held.take().run()
        }
    }

    /**
     * Given no Wear OS phone module in the app, when `getWatchStatus` runs, then every field is
     * false and `lastError` null; given the module's status hook, then its JSON is the answer.
     */
    @Test
    fun watchStatusComesFromTheModuleHook() {
        WearHooks.status = null
        val off = JSONObject(call("{}", plugin::getWatchStatus).values.single().second)
        assertEquals(false, off.getBoolean("supported"))
        assertEquals(false, off.getBoolean("paired"))
        assertEquals(false, off.getBoolean("watchAppInstalled"))
        assertEquals(false, off.getBoolean("mirroring"))
        assertTrue(off.isNull("lastError"))
        WearHooks.status = {
            JSONObject().put("supported", true).put("paired", true).put("watchAppInstalled", true)
                .put("mirroring", false).put("lastError", "payloadTooLarge")
        }
        try {
            val on = JSONObject(call("{}", plugin::getWatchStatus).values.single().second)
            assertEquals(true, on.getBoolean("watchAppInstalled"))
            assertEquals("payloadTooLarge", on.getString("lastError"))
        } finally {
            WearHooks.status = null
        }
    }

    /**
     * Given a group's secrets, when one is set, set again or deleted, then the group's watch
     * revision changes each time (the mirror's digest moves, the watch pulls); deleting a name
     * not stored and a change in another group leave it as it was; a `secretHosts` change
     * moves every group's.
     */
    @Test
    fun secretChangesRotateTheWatchRevision() {
        val keystore = Secrets.key
        val k = javax.crypto.KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
        Secrets.key = { k }
        try {
            val g = WidgetSanitizer.sanitizeGroup("group.e2e.s", c.packageName)
            assertNull(Secrets.rev(c, g))
            assertTrue(call("""{"group":"group.e2e.s","name":"TOKEN","value":"a"}""", plugin::setWidgetSecret).values.single().first)
            val r1 = Secrets.rev(c, g)!!
            call("""{"group":"group.e2e.s","name":"TOKEN","value":"b"}""", plugin::setWidgetSecret)
            val r2 = Secrets.rev(c, g)!!
            assertNotEquals(r1, r2)
            call("""{"group":"group.e2e.other","name":"TOKEN","value":"x"}""", plugin::setWidgetSecret)
            assertEquals(r2, Secrets.rev(c, g))
            call("""{"group":"group.e2e.s","name":"NONE"}""", plugin::deleteWidgetSecret)
            assertEquals(r2, Secrets.rev(c, g))
            call("""{"group":"group.e2e.s","name":"TOKEN"}""", plugin::deleteWidgetSecret)
            val r3 = Secrets.rev(c, g)!!
            assertNotEquals(r2, r3)
            Secrets.setHosts(c, listOf("api.example.com"))
            assertNotEquals("a secretHosts change moves it too", r3, Secrets.rev(c, g))
        } finally {
            Secrets.key = keystore
        }
    }
}
