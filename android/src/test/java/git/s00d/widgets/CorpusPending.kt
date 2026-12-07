package git.s00d.widgets

import android.app.Activity
import android.content.Context
import app.tauri.plugin.Invoke
import com.fasterxml.jackson.databind.ObjectMapper
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.util.concurrent.LinkedBlockingQueue

/** ADR 0012 core 6 on Android: the plugin takes only the envelopes of the streams the host
 *  asks for; the rest stay queued in the prefs (Rust holds nothing). */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusPending {
    private val c: Context = org.robolectric.RuntimeEnvironment.getApplication()

    /**
     * Given a queue `[tap, $state]` in the group's prefs,
     * when the host polls with `streams: ["action"]`,
     * then it gets the tap and the `$state` envelope stays queued;
     * when it polls with `streams: ["state"]`, then it gets the `$state` one and the queue is empty.
     */
    @Test
    fun theBridgeTakesOnlyOpenStreams() {
        val group = "group.test"
        val prefs = c.getSharedPreferences(WidgetSanitizer.sanitizeGroup(group, c.packageName), Context.MODE_PRIVATE)
        val tap = JSONObject().put("action", "open").put("ts", 2).put("widgetId", "w").put("group", group).put("instance", "42")
        val state = JSONObject().put("action", "\$state").put("ts", 1).put("widgetId", "w").put("group", group)
            .put("payload", """{"widgetId":"w","state":{"on":true}}""")
        prefs.edit().putString(WidgetStoreKeys.PENDING_ACTIONS, JSONArray().put(tap).put(state).toString()).commit()
        val plugin = WidgetBridgePlugin(Robolectric.buildActivity(Activity::class.java).get())

        val first = poll(plugin, """{"group":"$group","streams":["action"]}""")
        assertEquals(listOf("open"), first)
        // The tap's placement goes out with it (the app answers into that scope).
        assertEquals("42", lastResults.getJSONObject(0).optString("instance"))
        val kept = JSONArray((WidgetStoreKeys.read(prefs, WidgetStoreKeys.PENDING_ACTIONS) ?: "[]"))
        assertEquals(1, kept.length())
        assertEquals("\$state", kept.getJSONObject(0).getString("action"))

        assertEquals(listOf("\$state"), poll(plugin, """{"group":"$group","streams":["state"]}"""))
        assertEquals(0, JSONArray((WidgetStoreKeys.read(prefs, WidgetStoreKeys.PENDING_ACTIONS) ?: "[]")).length())
    }

    /** Given each `tests/fixtures/pending` case (the files Rust `corpus_pending` and the iOS
     *  plugin run), when the queue is taken with its open streams, then taken and kept match. */
    @Test
    fun pendingFixturesMatch() {
        val dir = java.io.File(System.getProperty("fixtures.root") ?: "../tests/fixtures", "pending")
        val files = dir.listFiles { f -> f.extension == "json" }.orEmpty().sortedBy { it.name }
        assertTrue("fixtures in $dir", files.size >= 5)
        fun canon(a: JSONArray): List<Map<String, Any?>> = (0 until a.length()).map { i ->
            val o = a.getJSONObject(i)
            o.keys().asSequence().associateWith { k -> o.get(k).let { if (it == JSONObject.NULL) null else it.toString() } }
        }
        for (f in files) {
            val case = JSONObject(f.readText())
            val open = case.getJSONArray("open").let { a -> (0 until a.length()).map { a.getString(it) }.toSet() }
            val (taken, kept) = WidgetStoreKeys.takePending(case.getJSONArray("queue"), open)
            assertEquals("${f.name}: taken", canon(case.getJSONArray("taken")), canon(taken))
            assertEquals("${f.name}: kept", canon(case.getJSONArray("kept")), canon(kept))
        }
    }

    private var lastResults = JSONArray()

    /** One `pollPendingActions` over the bridge; the actions it answered with. */
    private fun poll(plugin: WidgetBridgePlugin, args: String): List<String> {
        val answers = LinkedBlockingQueue<Pair<Boolean, String>>()
        plugin.pollPendingActions(Invoke(1, "pollPendingActions", 2, 3, { cb, data -> answers.put((cb == 2L) to data) }, args, ObjectMapper()))
        val (ok, body) = answers.take()
        assertTrue(body, ok)
        val results = JSONObject(body).getJSONArray("results")
        lastResults = results
        return (0 until results.length()).map { results.getJSONObject(it).getString("action") }
    }
}
