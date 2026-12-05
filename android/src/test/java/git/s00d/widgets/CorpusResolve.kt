package git.s00d.widgets

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** Order-independent JSON comparison (numbers by value). */
internal fun canon(v: Any?): Any? = when (v) {
    null, JSONObject.NULL -> null
    is JSONObject -> v.keys().asSequence().sorted().associateWith { canon(v.opt(it)) }
    is JSONArray -> (0 until v.length()).map { canon(v.opt(it)) }
    is Number -> v.toDouble()
    else -> v
}

/** Shared `tests/fixtures/resolve` and `tests/fixtures/parsing` vectors: the same files `src/resolve.rs`, the Swift and the TypeScript ports run. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusResolve {
    /** Given the shared resolve fixtures, when each resolves, then the output matches the expected JSON of every port. */
    @Test
    fun sharedFixtures() = runDir("resolve")

    /** Given configs with invalid, out-of-range or wrong-type values, when each resolves, then every port falls back to the same documented default. */
    @Test
    fun parsingFixtures() = runDir("parsing")

    /** Given stored activity templates (`tests/fixtures/activity/`), when a request names one, then the template resolves in its own scope (strings, templates, root `when`) and the request's own fields win, as in Rust `resolve_activity`. */
    @Test
    fun activityFixtures() = runDir("activity") { name, c ->
        val ctx = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        val template = c.getJSONObject("template")
        val bundled = JSONObject().put("activities", JSONObject().put("trip", template)).toString().toByteArray()
        val got = ActivityNotifications.expandTemplate(ctx, c.getJSONObject("content"), "corpus.activity", bundled)
        assertEquals(name, canon(c.get("expected")), canon(got))
    }

    /** Given a widget drawn once (`tests/fixtures/tap/`), when keys are tapped several times before it redraws, then each tap fills `{{state.…}}` from the state the earlier taps left, through the store's locked tap ([WidgetStoreKeys.tapLocked]), as Rust `run_tap_case`. */
    @Test
    fun tapFixtures() = runDir("tap") { name, c ->
        val ctx = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        val prefs = ctx.getSharedPreferences("corpus.tap.$name", android.content.Context.MODE_PRIVATE)
        val config = c.getJSONObject("config")
        val x = c.getJSONObject("ctx")
        val defaults = config.opt("state")
        // `ctx.state` is the stored layer over the config's defaults.
        (x.opt("state") as? JSONObject)?.let { WidgetStoreKeys.writeState(prefs, "w", null, it, replace = true) }
        val state = WidgetStoreKeys.readState(prefs, "w", null, defaults)
        val drawn = Resolve.resolve(config, Resolve.Context(x.getLong("nowMs"), x.optString("locale"), state = state))
        val actions = JSONArray()
        val taps = c.getJSONArray("taps")
        for (i in 0 until taps.length()) {
            val el = taps.getString(i).split('/').drop(1).fold(drawn as Any?) { cur, seg ->
                when (cur) {
                    is JSONObject -> cur.opt(seg)
                    is JSONArray -> cur.opt(seg.toInt())
                    else -> null
                }
            } as JSONObject
            val filled = WidgetStoreKeys.tapLocked(prefs, "corpus.tap.$name", "w", null, defaults, el).first!!
            if (filled.has("action")) {
                actions.put(JSONObject().put("action", filled.opt("action")).put("payload", filled.opt("payload") ?: JSONObject.NULL))
            }
        }
        assertEquals("$name actions", canon(c.get("expectedActions")), canon(actions))
        assertEquals("$name state", canon(c.get("expectedState")), canon(WidgetStoreKeys.readState(prefs, "w", null, defaults)))
    }

    /** Given configs with and without `extraLarge` (`tests/fixtures/sizes/`), when Glance picks a layout for each size, then `extraLarge` falls back to `large` and the other sizes reach `extraLarge` last, as in the Rust, Swift and TypeScript renderers (Glance itself never asks for `extraLarge`). */
    @Test
    fun sizeFixtures() = runDir("sizes") { name, file ->
        val cases = file.getJSONArray("cases")
        for (i in 0 until cases.length()) {
            val c = cases.getJSONObject(i)
            val size = c.getString("size")
            assertEquals("$name case $i ($size)", c.getString("expected"), layoutFor(c.getJSONObject("config"), size)?.optString("content"))
        }
    }

    /** Fixture format v3: `platforms` lists the ports that run a case (all when absent); a bad list or the old `skip` fails. */
    private fun runDir(sub: String, run: (String, JSONObject) -> Unit = ::runCase) {
        val ports = setOf("rust", "ts", "swift", "kotlin")
        val dir = File(System.getProperty("fixtures.root") ?: "../tests/fixtures", sub)
        val files = dir.listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }
        var listed = 0
        val ran = mutableListOf<String>()
        for (f in files) {
            val c = JSONObject(f.readText())
            assertTrue("${f.name}: `skip` is gone: list the ports in `platforms`", !c.has("skip"))
            if (c.has("platforms")) {
                val p = c.optJSONArray("platforms")
                val names = p?.let { a -> (0 until a.length()).map { a.opt(it) } }.orEmpty()
                assertTrue("${f.name}: bad `platforms`", names.isNotEmpty() && names.all { it in ports })
                if ("kotlin" !in names) continue
            }
            listed++
            run(f.name, c)
            ran += f.name
        }
        println("$sub fixtures ran (kotlin): ${ran.size} of ${files.size}")
        assertTrue("no $sub fixtures", listed > 0)
        assertEquals("$sub: fixtures listing kotlin were not run", listed, ran.size)
    }

    private fun runCase(name: String, c: JSONObject) {
        val config = c.getJSONObject("config")
        val x = c.getJSONObject("ctx")
        val rc = Resolve.Context(
            x.getLong("nowMs"),
            x.optString("locale"),
            if (x.has("instance")) x.getString("instance") else null,
            Resolve.mergeData(listOf(config.opt("data"), x.opt("data"))),
            Resolve.mergeData(listOf(config.opt("state"), x.opt("state"))),
            x.opt("env"),
            x.optBoolean("isPreview", false),
        )
        assertEquals(name, canon(c.get("expected")), canon(Resolve.resolve(config, rc)))
        val want = if (c.has("nextChangeMs")) c.getLong("nextChangeMs") else null
        assertEquals(name, want, Resolve.nextChangeMs(config, rc.nowMs))
        if (c.has("source") && c.isNull("source")) assertNull(name, Resolve.sourceRequest(config, rc))
        c.optJSONObject("source")?.let { s ->
            val got = Resolve.sourceRequest(config, rc)
            assertNotNull(name, got)
            assertEquals(name, s.getString("url"), got!!.url)
            assertEquals(name, s.getString("method"), got.method)
            assertEquals(name, canon(s.getJSONObject("headers")), got.headers)
            assertEquals(name, if (s.isNull("body")) null else s.getString("body"), got.body)
            assertEquals(name, s.getInt("refreshMinutes"), got.refreshMinutes)
        }
    }
}
