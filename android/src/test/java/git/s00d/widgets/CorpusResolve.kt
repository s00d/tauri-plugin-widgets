package git.s00d.widgets

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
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

/** Shared `tests/fixtures/resolve` vectors: the same files `src/resolve.rs`, the Swift and the TypeScript ports run. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusResolve {
    /** Given the shared resolve fixtures, when each resolves, then the output matches the expected JSON of every port. */
    @Test
    fun sharedFixtures() {
        val dir = File(System.getProperty("fixtures.root") ?: "../tests/fixtures", "resolve")
        val files = dir.listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }
        assertTrue("fixtures in $dir", files.size >= 5)
        val ran = mutableListOf<String>()
        for (f in files) {
            val c = JSONObject(f.readText())
            // Fixture format v2: `platforms` allow-list, `skip: {kotlin: reason}`.
            val platforms = c.optJSONArray("platforms")
            if (platforms != null && (0 until platforms.length()).none { platforms.optString(it) == "kotlin" }) {
                println("resolve fixture skipped (platforms): ${f.name}")
                continue
            }
            val skip = c.optJSONObject("skip")
            if (skip != null && skip.has("kotlin")) {
                println("resolve fixture skipped (${skip.optString("kotlin")}): ${f.name}")
                continue
            }
            val config = c.getJSONObject("config")
            val x = c.getJSONObject("ctx")
            val rc = Resolve.Context(
                x.getLong("nowMs"),
                x.optString("locale"),
                if (x.has("instance")) x.getString("instance") else null,
                Resolve.mergeData(listOf(config.opt("data"), x.opt("data"))),
                // `state` beside `data` (case input, or the case root): merged over `config.state`.
                Resolve.mergeData(listOf(config.opt("state"), c.opt("state"), x.opt("state"))),
                x.opt("env"),
            )
            ran += f.name
            assertEquals(f.name, canon(c.get("expected")), canon(Resolve.resolve(config, rc)))
            val want = if (c.has("nextChangeMs")) c.getLong("nextChangeMs") else null
            assertEquals(f.name, want, Resolve.nextChangeMs(config, rc.nowMs))
            if (c.has("source") && c.isNull("source")) assertNull(f.name, Resolve.sourceRequest(config, rc))
            c.optJSONObject("source")?.let { s ->
                val got = Resolve.sourceRequest(config, rc)!!
                assertEquals(f.name, s.getString("url"), got.url)
                assertEquals(f.name, s.getString("method"), got.method)
                assertEquals(f.name, canon(s.getJSONObject("headers")), got.headers)
                assertEquals(f.name, s.optString("body"), got.body)
                assertEquals(f.name, s.getInt("refreshMinutes"), got.refreshMinutes)
            }
        }
        println("resolve fixtures executed (kotlin): ${ran.joinToString(",")}")
        // The `env` root (activity presentation) and the JSX-built small layout are part of the Kotlin contract too.
        for (must in listOf("env.json", "env-missing.json", "jsx-env-small.json")) assertTrue("$must not executed", must in ran)
    }
}
