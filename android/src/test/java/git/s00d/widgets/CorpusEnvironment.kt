package git.s00d.widgets

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/**
 * The corpus under device settings the geometry snapshots do not cover: RTL, night, another
 * density, large font. Every case must still render; a probe row shows each setting took effect.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w411dp-h891dp-xxhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class CorpusEnvironment {
    /** A row "A" "B", 12 sp, semantic `label` colour, no background (the colour follows night). */
    private val probe = JSONObject().put(
        "small",
        JSONObject().put("type", "hstack").put("spacing", 8).put(
            "children",
            JSONArray()
                .put(JSONObject().put("type", "text").put("content", "A").put("fontSize", 12).put("color", "label"))
                .put(JSONObject().put("type", "text").put("content", "B").put("fontSize", 12).put("color", "label")),
        ),
    ).toString()

    private data class Txt(val text: String, val x: Int, val px: Int, val color: String)

    private fun texts(n: JSONObject, x0: Int = 0, out: MutableList<Txt> = mutableListOf()): List<Txt> {
        val x = x0 + n.getJSONArray("rect").getInt(0)
        if (n.has("text")) out += Txt(n.getString("text"), x, n.getInt("px"), n.getString("color"))
        val k = n.optJSONArray("children") ?: return out
        for (i in 0 until k.length()) texts(k.getJSONObject(i), x, out)
        return out
    }

    private fun probeTexts(): Pair<Txt, Txt> {
        val t = texts(RenderHarness.render(probe, "small").tree)
        return t.single { it.text == "A" } to t.single { it.text == "B" }
    }

    /** Every corpus case renders (no throw, no literal null, a bitmap) under the current settings. */
    private fun renderAll() {
        val failures = CorpusGeometry.collectCases().mapNotNull { (id, file, size) ->
            runCatching {
                val r = RenderHarness.render(file.readText(), size)
                assertTrue(r.bitmap.width > 0 && r.bitmap.height > 0)
                assertFalse("literal null", r.tree.toString().contains("\"text\":\"null\""))
            }.exceptionOrNull()?.let { "$id[$size]: $it" }
        }
        if (failures.isNotEmpty()) fail(failures.joinToString("\n"))
    }

    private val dp get() = RuntimeEnvironment.getApplication().resources.displayMetrics.density

    /** Given an RTL locale, when the corpus renders, then every case renders and a row runs right to left. */
    @Test
    // Robolectric takes the layout direction from the locale: `+ldrtl` alone stays LTR.
    @Config(qualifiers = "ar-ldrtl-w411dp-h891dp-xxhdpi")
    fun rightToLeft() {
        // The launcher that applies the views supports RTL; this library's manifest says nothing.
        val info = RuntimeEnvironment.getApplication().applicationInfo
        info.flags = info.flags or android.content.pm.ApplicationInfo.FLAG_SUPPORTS_RTL
        renderAll()
        val (a, b) = probeTexts()
        assertTrue("A at ${a.x} should be right of B at ${b.x}", a.x > b.x)
    }

    /** Given night mode, when the corpus renders, then every case renders and `label` takes its night colour. */
    @Test
    @Config(qualifiers = "+night")
    fun night() {
        renderAll()
        assertEquals("#FFF2F2F7", probeTexts().first.color)
    }

    /** Given an xhdpi screen, when the corpus renders, then every case renders and sizes follow the density. */
    @Test
    @Config(qualifiers = "+xhdpi")
    fun otherDensity() {
        renderAll()
        assertEquals(2f, dp)
        assertEquals(24, probeTexts().first.px) // 12 sp × 2
        assertEquals(340, RenderHarness.render(probe, "small").bitmap.width) // 170 dp × 2
    }

    /** Given the largest font scale, when the corpus renders, then every case renders and text sizes scale. */
    @Test
    fun largeFont() {
        RuntimeEnvironment.setFontScale(2f)
        renderAll()
        assertEquals(dayLabel, probeTexts().first.color)
        assertEquals((12 * 2 * dp).toInt(), probeTexts().first.px)
    }

    private val dayLabel = "#FF111111"
}
