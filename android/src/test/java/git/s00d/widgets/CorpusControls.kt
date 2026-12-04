package git.s00d.widgets

import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** Shared `tests/fixtures/controls` vectors: what a control shows, the files `resolve_control`, the TypeScript and Swift ports run. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusControls {
    /** Given each control fixture, when [TileDisplay] resolves it with the fixture's context (data and state merged over the control's own, as a tile does), then title, value, symbol, toggle state and tint are the expected ones. */
    @Test
    fun sharedFixtures() {
        val dir = File(System.getProperty("fixtures.root") ?: "../tests/fixtures", "controls")
        val files = dir.listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }
        var ran = 0
        for (f in files) {
            val c = JSONObject(f.readText())
            val p = c.optJSONArray("platforms")
            if (p != null && (0 until p.length()).none { p.opt(it) == "kotlin" }) continue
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
            val d = TileDisplay.resolve(config, ctx)
            val got = JSONObject()
                .put("title", d.title)
                .put("value", d.value ?: JSONObject.NULL)
                .put("symbol", d.symbol)
                .put("isOn", d.isOn ?: JSONObject.NULL)
                .put("tint", d.tint ?: JSONObject.NULL)
            assertEquals(f.name, canon(c.getJSONObject("expected")), canon(got))
            ran++
        }
        assertTrue("no control fixtures", ran > 0)
    }
}
