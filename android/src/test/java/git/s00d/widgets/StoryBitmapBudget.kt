package git.s00d.widgets

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import java.io.File

/**
 * Given a preset whose cells carry border / gradient / shadow chrome,
 * when it is rendered at the emulator's screen (1078x2399 @ 2.625),
 * then its RemoteViews bitmaps fit one launcher size's share of the system cap
 * (AppWidgetManager: 6 × w × h, sent once per portrait / landscape size).
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [35], qualifiers = "w411dp-h914dp-420dpi")
class StoryBitmapBudget {
    private fun bytes(json: String, size: String): Long {
        val rv = RenderHarness.render(json, size).remoteViews
        val m = android.widget.RemoteViews::class.java.getDeclaredMethod("estimateMemoryUsage")
        m.isAccessible = true
        return (m.invoke(rv) as Number).toLong()
    }

    private val share: Long get() = BitmapBudget.systemLimit(RuntimeEnvironment.getApplication()) / 2

    private fun assertFits(name: String, json: String) {
        for (size in listOf("small", "medium", "large")) {
            val b = bytes(json, size)
            println("BUDGET $name $size $b / $share")
            assertTrue("$name $size: $b bytes > $share (one size's share of the RemoteViews cap)", b <= share)
        }
    }

    @Test
    fun liveMetricsFits() =
        assertFits("live-metrics", File(RenderHarness.fixturesRoot(), "presets/live-metrics.json").readText())

    @Test
    fun trafficLightFits() =
        assertFits("traffic-light", File(RenderHarness.fixturesRoot(), "presets/traffic-light.json").readText())

    @Test
    fun manyChromeLayersAreDownsampled() {
        // Each bordered, gradient, shadowed child would bake at the whole widget size.
        val kids = JSONArray()
        repeat(10) {
            kids.put(
                JSONObject().put("type", "vstack")
                    .put("background", JSONObject().put("colors", JSONArray().put("#ff0000").put("#0000ff")))
                    .put("border", JSONObject().put("color", "#22c55e").put("width", 1))
                    .put("shadow", JSONObject().put("radius", 6))
                    .put("children", JSONArray().put(JSONObject().put("type", "text").put("content", "row $it"))),
            )
        }
        val el = JSONObject().put("type", "vstack").put("children", kids)
        assertFits("stress", JSONObject().put("small", el).put("medium", el).put("large", el).toString())
    }

    /** Given a budget of 1000 bytes, when two 100 × 100 bitmaps go over it, then together they stay within it (a 64 × 64 floor made each one 16 KB past the cap). */
    @Test
    fun overBudgetBitmapsStayWithinTheCap() {
        val budget = BitmapBudget(1_000)
        val a = budget.fit(android.graphics.Bitmap.createBitmap(100, 100, android.graphics.Bitmap.Config.ARGB_8888))
        val b = budget.fit(android.graphics.Bitmap.createBitmap(100, 100, android.graphics.Bitmap.Config.ARGB_8888))
        val total = a.allocationByteCount + b.allocationByteCount
        assertTrue("$total bytes > 1000", total <= 1_000)
    }

    /** Given a gradient background on a 10000 × 10000 dp frame, when its chrome is baked, then the bitmap is at most the screen's longer side each way (it was 10000 × 10000 px, 400 MB). */
    @Test
    fun hugeFrameChromeIsCappedAtTheScreen() {
        val ctx = RuntimeEnvironment.getApplication()
        val el = JSONObject("""{"frame":{"width":10000,"height":10000},"background":{"colors":["#ff0000","#0000ff"]}}""")
        val bmp = buildStyleChromeBitmap(ctx, GlanceInk(ctx), el)!!
        val side = ctx.resources.displayMetrics.let { maxOf(it.widthPixels, it.heightPixels) }
        assertTrue("${bmp.width} x ${bmp.height} > $side", bmp.width <= side && bmp.height <= side)
    }
}
