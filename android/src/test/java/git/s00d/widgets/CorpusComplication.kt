package git.s00d.widgets

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** Shared `tests/fixtures/complication` vectors (ADR 0014): the files `resolve_complication` runs. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusComplication {
    /** Given each complication fixture, when [Resolve.complication] resolves it with the fixture's context (data and state merged over the config's own, as the watch does), then text, title, value, range, icon and tap are the expected ones. */
    @Test
    fun sharedFixtures() {
        val dir = File(System.getProperty("fixtures.root") ?: "../tests/fixtures", "complication")
        val files = dir.listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }
        for (f in files) {
            val c = JSONObject(f.readText())
            val config = c.getJSONObject("config")
            val x = c.getJSONObject("ctx")
            val ctx = Resolve.Context(
                0,
                x.optString("locale"),
                if (x.has("instance")) x.getString("instance") else null,
                Resolve.mergeData(listOf(config.opt("data"), x.opt("data"))),
                Resolve.mergeData(listOf(config.opt("state"), x.opt("state"))),
                x.opt("env"),
            )
            assertEquals(f.name, canon(c.getJSONObject("expected")), canon(Resolve.complication(config, ctx)))
        }
        assertTrue("no complication fixtures", files.isNotEmpty())
    }

    /** Given a config without a `complication` slot, when it resolves, then there is nothing to show. */
    @Test
    fun noSlot() {
        val config = JSONObject("""{"small":{"type":"text","content":"x"}}""")
        assertNull(Resolve.complication(config, Resolve.Context(0, "en", null, null, null, null)))
    }
}
