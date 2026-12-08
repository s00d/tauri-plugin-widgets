package git.s00d.widgets

import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import java.io.File

/**
 * Widget JSON never crashes the Glance renderer: the shared inputs of every port
 * (`tests/fixtures/render-safety/extremes.json`): zero, inverted and huge spans, negative and
 * huge sizes, bars and charts inside a `link`.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35])
class StoryRenderSafety {
    private fun walk(o: JSONObject, out: MutableList<JSONObject>) {
        out += o
        val kids = o.optJSONArray("children") ?: return
        for (i in 0 until kids.length()) kids.optJSONObject(i)?.let { walk(it, out) }
    }

    private fun assertSane(where: String, tree: JSONObject) {
        val r = tree.getJSONArray("rect")
        for (i in 0 until r.length()) assertTrue("$where: rect $r", r.getInt(i) >= 0)
        val kids = tree.optJSONArray("children") ?: return
        for (i in 0 until kids.length()) assertSane(where, kids.getJSONObject(i))
    }

    /**
     * Given each fixture element, When it is rendered as a widget and each of its progress /
     * gauge / chart / canvas nodes is drawn to a bitmap, Then nothing throws and every view
     * and bitmap has a non-negative size.
     */
    @Test
    fun extremeInputsRenderWithoutThrowing() {
        val context = RuntimeEnvironment.getApplication()
        val els = JSONObject(File(RenderHarness.fixturesRoot(), "render-safety/extremes.json").readText())
            .getJSONArray("elements")
        for (i in 0 until els.length()) {
            val el = els.getJSONObject(i)
            val where = "#$i $el"
            val rendered = runCatching { RenderHarness.render(JSONObject().put("small", el).toString(), "small") }
                .getOrElse { throw AssertionError("$where: $it", it) }
            assertSane(where, rendered.tree)
            val nodes = mutableListOf<JSONObject>()
            walk(el, nodes)
            for (n in nodes) {
                val bmp = runCatching {
                    when (n.optString("type")) {
                        "progress" -> drawProgressBitmap(context, GlanceInk(context), n, 50)
                        "gauge" -> drawGaugeBitmap(context, GlanceInk(context), n, 50)
                        "chart" -> drawChartBitmap(context, GlanceInk(context), n)
                        "canvas" -> drawCanvasBitmap(context, GlanceInk(context), n)
                        else -> null
                    }
                }.getOrElse { throw AssertionError("$where: $it", it) } ?: continue
                assertTrue("$where: bitmap ${bmp.width}x${bmp.height}", bmp.width > 0 && bmp.height > 0)
            }
        }
    }
}
