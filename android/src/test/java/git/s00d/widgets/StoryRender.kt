package git.s00d.widgets

import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import androidx.compose.ui.graphics.toArgb
import java.io.File

/** Glance renderer: layout math helpers, then rendered trees for the v2 IR fields. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [24, 26, 31, 34, 35], qualifiers = "w411dp-h891dp-xxhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StoryRender {
    private fun kids(n: Int) = List(n) { JSONObject().put("type", "text") }

    /** Given host sizes, children and timed / labelled values, when the layout helpers run, then family, justify plan, list scrolling, progress fraction and spoken descriptions follow the rules. */
    @Test
    fun layoutMathAndDescriptions() {
        // Family follows the composed size; lock-screen hosts get the small layout.
        assertEquals("small", TauriGlanceWidget.familyFor(170f, 170f))
        assertEquals("medium", TauriGlanceWidget.familyFor(360f, 170f))
        assertEquals("medium", TauriGlanceWidget.familyFor(180f, 110f))
        assertEquals("large", TauriGlanceWidget.familyFor(360f, 380f))
        assertEquals("small", TauriGlanceWidget.familyFor(400f, 100f))
        assertEquals("small", TauriGlanceWidget.familyFor(352f, 339f, android.appwidget.AppWidgetProviderInfo.WIDGET_CATEGORY_KEYGUARD))
        assertEquals("large", TauriGlanceWidget.familyFor(352f, 339f, android.appwidget.AppWidgetProviderInfo.WIDGET_CATEGORY_HOME_SCREEN))

        assertEquals(JustifyPlan(0, 1, 0, true), justifyPlan("spaceBetween", kids(3), 4))
        assertEquals(JustifyPlan(1, 2, 1, false), justifyPlan("spaceAround", kids(3), 0))
        assertEquals(JustifyPlan(1, 0, 1, true), justifyPlan("center", kids(2), 6))
        // Over the 10-child budget: fixed spacing moves onto the children, then spaceAround → spaceEvenly.
        assertEquals(JustifyPlan(1, 1, 1, false, true), justifyPlan("spaceAround", kids(4), 4))
        assertEquals(JustifyPlan(0, 0, 0, false, true), justifyPlan("spaceEvenly", kids(6), 4))
        // No justify: a Spacer per gap while children + gaps fit 10, padding past it.
        assertEquals(JustifyPlan(0, 0, 0, true, false), justifyPlan("", kids(5), 10))
        assertEquals(JustifyPlan(0, 0, 0, false, true), justifyPlan("", kids(6), 10))
        assertEquals(JustifyPlan(0, 0, 0, false, false), justifyPlan("", kids(9), 0))
        // A flex spacer already takes the free space.
        assertEquals(JustifyPlan(0, 0, 0, false), justifyPlan("center", kids(2) + JSONObject().put("type", "spacer"), 0))

        // list-20-items (large, 360×380 dp): 20 rows of 12 sp fit, 30 overflow and scroll.
        assertFalse(listScrolls(20, 12.0, 2, verticalPaddingDp(8), 380f))
        assertTrue(listScrolls(30, 12.0, 2, verticalPaddingDp(8), 380f))
        assertTrue(listScrolls(8, 14.0, 4, 0.0, 110f))
        assertFalse(listScrolls(3, 14.0, 2, 0.0, 110f))
        assertFalse(listScrolls(0, 14.0, 2, 0.0, 110f))
        assertFalse("unknown size never scrolls", listScrolls(99, 14.0, 2, 0.0, 0f))
        assertEquals(16.0, verticalPaddingDp(8), 0.0)
        assertEquals(7.0, verticalPaddingDp(JSONObject("{\"top\":3,\"bottom\":4,\"leading\":9}")), 0.0)
        assertEquals(0.0, verticalPaddingDp(null), 0.0)

        val timed = El(JSONObject().put("startAt", 1000).put("endAt", 2000))
        assertEquals(0.5, timeDrivenFraction(timed, 1500)!!, 1e-9)
        assertEquals(1.0, timeDrivenFraction(timed, 5000)!!, 1e-9)
        assertEquals(0.0, timeDrivenFraction(timed, 0)!!, 1e-9)
        assertNull(timeDrivenFraction(El(JSONObject().put("value", 1)), 0))

        fun el(json: String) = El(JSONObject(json))
        assertEquals("Steps 45%", valueDescription(el("""{"type":"progress","value":0.45,"label":"Steps"}"""), "progress", 0.45, 45))
        assertEquals("72 bpm", valueDescription(el("""{"type":"gauge","value":72,"currentValueLabel":"72 bpm"}"""), "gauge", 72.0, 50))
        assertEquals("Done", valueDescription(el("""{"type":"progress","value":1,"accessibilityLabel":"Done"}"""), "progress", 1.0, 100))
        val chart = el("""{"type":"chart","chartType":"line","chartData":[{"label":"Mon","value":3},{"label":"Tue","value":5.5}]}""")
        assertEquals("line chart: Mon 3, Tue 5.5", chartDescription(chart))
        assertEquals("line chart: Mon 3, …", chartDescription(chart, maxPoints = 1))
    }

    private fun texts(node: JSONObject, out: MutableList<String> = mutableListOf()): List<String> {
        node.optString("text").takeIf { it.isNotEmpty() }?.let { out += it }
        val c = node.optJSONArray("children") ?: return out
        for (i in 0 until c.length()) texts(c.getJSONObject(i), out)
        return out
    }

    private fun kinds(node: JSONObject, out: MutableList<String> = mutableListOf()): List<String> {
        out += node.optString("kind")
        val c = node.optJSONArray("children") ?: return out
        for (i in 0 until c.length()) kinds(c.getJSONObject(i), out)
        return out
    }

    private fun fixture(name: String) = File(RenderHarness.fixturesRoot(), "core/$name.json").readText()

    private fun small(el: JSONObject) = JSONObject().put("small", el).toString()

    /** Absolute [left, right, top, bottom] of the first TextView whose text is [text]. */
    private fun spanOf(node: JSONObject, text: String, x0: Int = 0, y0: Int = 0): IntArray? {
        val r = node.getJSONArray("rect")
        val left = x0 + r.getInt(0)
        val top = y0 + r.getInt(1)
        if (node.optString("text") == text) return intArrayOf(left, left + r.getInt(2), top, top + r.getInt(3))
        val c = node.optJSONArray("children") ?: return null
        for (i in 0 until c.length()) spanOf(c.getJSONObject(i), text, left, top)?.let { return it }
        return null
    }

    private fun imageSpans(node: JSONObject, x0: Int = 0, out: MutableList<IntArray> = mutableListOf()): List<IntArray> {
        val r = node.getJSONArray("rect")
        val left = x0 + r.getInt(0)
        if (node.optString("kind") == "ImageView" && r.getInt(2) > 0) out += intArrayOf(left, left + r.getInt(2), r.getInt(3))
        val c = node.optJSONArray("children") ?: return out
        for (i in 0 until c.length()) imageSpans(c.getJSONObject(i), left, out)
        return out
    }

    /** Given two flex columns each holding a 200 × 200 canvas (Analog Clock's faces) in a widget too narrow for both, when it renders, then each canvas scales down uniformly to its column (the documented "renderer fits them with uniform scale"), so neither face is cut at the widget edge. */
    @Test
    @Config(sdk = [26, 31, 34, 35])
    fun canvasScalesDownToItsSlot() {
        val face = """{"type":"canvas","width":200,"height":200,"elements":[{"draw":"circle","cx":100,"cy":100,"r":90,"fill":"#ff0000"}]}"""
        val json = JSONObject().put("medium", JSONObject("""{"type":"hstack","spacing":10,"children":[
            {"type":"vstack","flex":1,"children":[$face]},{"type":"vstack","flex":1,"children":[$face]}]}""")).toString()
        val (wDp, _) = RenderHarness.viewportFor("medium")
        val widthPx = (wDp * RuntimeEnvironment.getApplication().resources.displayMetrics.density).toInt()
        val faces = imageSpans(RenderHarness.render(json, "medium").tree)
        assertEquals("two faces: ${faces.map { it.toList() }}", 2, faces.size)
        for (f in faces) {
            assertTrue("inside the widget: ${f.toList()} of $widthPx", f[1] <= widthPx)
            assertTrue("fits its column: ${f.toList()} of $widthPx", f[1] - f[0] <= widthPx / 2)
            assertEquals("square kept: ${f.toList()}", (f[1] - f[0]).toDouble(), f[2].toDouble(), 3.0)
        }
    }

    /** Given a 400 dp canvas with no height (its default 100 dp) in a small widget, when it renders, then it scales down with its 4 : 1 shape kept (only the width shrank, the default height stayed, and the picture was squashed). */
    @Test
    @Config(sdk = [34])
    fun canvasWithOneSideScalesUniformly() {
        val canvas = """{"type":"canvas","width":400,"elements":[{"draw":"circle","cx":50,"cy":50,"r":40,"fill":"#ff0000"}]}"""
        val json = JSONObject().put("small", JSONObject("""{"type":"vstack","children":[$canvas]}""")).toString()
        val spans = imageSpans(RenderHarness.render(json, "small").tree)
        assertEquals("one canvas: ${spans.map { it.toList() }}", 1, spans.size)
        val c = spans[0]
        assertEquals("4 : 1 kept: ${c.toList()}", 4.0, (c[1] - c[0]).toDouble() / c[2], 0.1)
    }

    /** Given a stack framed by width and `aspectRatio` only (160 dp × 1/4 = 40 dp tall) holding a 200 × 200 canvas, when it renders, then the canvas fits the 40 dp tall slot the stack is drawn at (the slot kept the parent's height and the canvas overflowed). */
    @Test
    @Config(sdk = [34])
    fun aspectRatioFramedStackSizesItsChildrensSlot() {
        val density = RuntimeEnvironment.getApplication().resources.displayMetrics.density
        val face = """{"type":"canvas","width":200,"height":200,"elements":[{"draw":"circle","cx":100,"cy":100,"r":90,"fill":"#ff0000"}]}"""
        val json = JSONObject().put("small", JSONObject("""{"type":"vstack","alignment":"leading","children":[
            {"type":"vstack","frame":{"width":160},"aspectRatio":4,"children":[$face]}]}""")).toString()
        val spans = imageSpans(RenderHarness.render(json, "small").tree)
        assertEquals("one canvas: ${spans.map { it.toList() }}", 1, spans.size)
        assertTrue("fits the 40 dp slot: ${spans[0].toList()}", spans[0][2] <= 40 * density + 1)
    }

    /** Given an unframed circular gauge in a slot smaller than its 56 dp ring (a 50 dp watch-like circle, a 40 dp cell), when it renders, then its picture is a square inside the slot that fills it (the 56 dp ring stuck out and was cut, the Swift / desktop fix); with room it stays 56 dp. */
    @Test
    @Config(sdk = [26, 34])
    fun unframedGaugeFitsASmallerSlot() {
        val density = RuntimeEnvironment.getApplication().resources.displayMetrics.density
        val gauge = """{"type":"gauge","value":0.75}"""
        for (side in listOf(50, 40)) {
            val json = JSONObject().put("small", JSONObject("""{"type":"vstack","alignment":"leading","children":[
                {"type":"vstack","frame":{"width":$side,"height":$side},"children":[$gauge]}]}""")).toString()
            val rings = imageSpans(RenderHarness.render(json, "small").tree)
            assertEquals("one ring: ${rings.map { it.toList() }}", 1, rings.size)
            val r = rings[0]
            val slotPx = side * density
            assertTrue("$side dp: ring ${r.toList()} wider than the slot ($slotPx px)", r[1] - r[0] <= slotPx + 1)
            assertTrue("$side dp: ring ${r.toList()} taller than the slot ($slotPx px)", r[2] <= slotPx + 1)
            assertTrue("$side dp: ring ${r.toList()} smaller than the slot ($slotPx px)", r[1] - r[0] >= slotPx - 2 * density)
            assertEquals("$side dp: square ${r.toList()}", (r[1] - r[0]).toDouble(), r[2].toDouble(), 2.0)
        }
        val wide = imageSpans(RenderHarness.render(JSONObject().put("medium", JSONObject("""{"type":"vstack","children":[$gauge]}""")).toString(), "medium").tree)
        assertEquals("56 dp with room: ${wide.map { it.toList() }}", 56 * density, (wide[0][1] - wide[0][0]).toFloat(), density)
    }

    /** Given a live timer with `alignment` center / trailing in a column, when it renders, then the Chronometer sits in the middle / at the end of the column and aligns its own text so (its box keeps slack for a growing count-up), like a text's alignment; without alignment it stays at the start. */
    @Test
    @Config(sdk = [26, 34])
    fun timerAlignmentPlacesTheChronometer() {
        fun chronoLeft(node: JSONObject, x0: Int = 0): Pair<Int, Int>? {
            val left = x0 + node.getJSONArray("rect").getInt(0)
            if (node.optString("kind") == "Chronometer") return left to node.getInt("hGravity")
            val c = node.optJSONArray("children") ?: return null
            for (i in 0 until c.length()) chronoLeft(c.getJSONObject(i), left)?.let { return it }
            return null
        }
        val start = java.time.Instant.ofEpochMilli(System.currentTimeMillis() - 3_600_000L).toString()
        val end = java.time.Instant.ofEpochMilli(System.currentTimeMillis() + 3_600_000L).toString()
        fun chrono(alignment: String?, column: String = ""): Pair<Int, Int> {
            val timer = JSONObject("""{"type":"timer","counting":"up","showHours":true,"startDate":"$start","targetDate":"$end","fontSize":28}""")
            alignment?.let { timer.put("alignment", it) }
            val stack = JSONObject().put("type", "vstack").put("children", JSONArray().put(timer))
            if (column.isNotEmpty()) stack.put("alignment", column)
            val cfg = JSONObject().put("medium", stack).toString()
            val tree = RenderHarness.render(cfg, "medium").tree
            return chronoLeft(tree) ?: error("no Chronometer: $tree")
        }
        fun left(alignment: String?, column: String = "") = chrono(alignment, column).first
        val (wDp, _) = RenderHarness.viewportFor("medium")
        val widthPx = (wDp * RuntimeEnvironment.getApplication().resources.displayMetrics.density).toInt()
        assertTrue("start", left(null) < widthPx / 10)
        val h = android.view.Gravity.HORIZONTAL_GRAVITY_MASK
        assertEquals("text at the start", android.view.Gravity.START and h, chrono(null).second)
        assertEquals("centred text", android.view.Gravity.CENTER_HORIZONTAL, chrono("center").second)
        assertEquals("text at the end", android.view.Gravity.END and h, chrono("trailing").second)
        assertTrue("center: ${left("center")} of $widthPx", left("center") in widthPx / 4 until widthPx / 2)
        assertTrue("trailing: ${left("trailing")} of $widthPx", left("trailing") > widthPx / 2)
        // The timer's own alignment wins over the column's, as a text's does (a leading column).
        assertTrue("center in a leading column: ${left("center", "leading")} of $widthPx", left("center", "leading") in widthPx / 4 until widthPx / 2)
    }

    /** Given Analog Clock's city rows (a label with a Material icon, a spacer, the time), when they render, then the label hugs its content and the time is drawn at the row's end. */
    @Test
    @Config(sdk = [26, 34])
    fun labelWithAGlyphHugsItsContent() {
        val cfg = JSONObject().put("medium", JSONObject("""{"type":"vstack","children":[
            {"type":"hstack","children":[{"type":"label","text":"Tokyo","systemName":"globe","fontSize":13},
            {"type":"spacer"},{"type":"text","content":"23:20","fontSize":13}]}]}""")).toString()
        val tree = RenderHarness.render(cfg, "medium").tree
        val (wDp, _) = RenderHarness.viewportFor("medium")
        val widthPx = (wDp * RuntimeEnvironment.getApplication().resources.displayMetrics.density).toInt()
        val time = spanOf(tree, "23:20")
        assertTrue("time drawn: $tree", time != null && time[1] - time[0] > 0)
        assertTrue("time at the end, inside: ${time!!.toList()} of $widthPx", time[0] > widthPx / 2 && time[1] <= widthPx)
        val label = spanOf(tree, "Tokyo")
        assertTrue("label hugs its text: ${label?.toList()}", label != null && label[1] < widthPx / 2)
    }

    /** Given a row whose texts are wider than the widget before a trailing button (Quote's author + source + "Next Quote", Fitness's title + timer + "+1 glass"), when it renders, then the button keeps its full label inside the widget, the row stays at the bottom, and the texts share the rest (each wraps in its part), like SwiftUI's HStack (least flexible first) and desktop flex-shrink; a short text stays at the start and the button at the end. */
    @Test
    @Config(sdk = [26, 31, 34, 35]) // text measuring: Robolectric NATIVE graphics starts at API 26
    fun rowTextsShrinkBeforeATrailingButton() {
        // Quote's large layout: text, spacer, divider, the row at the bottom.
        fun row(vararg texts: String) = JSONObject().put("medium", JSONObject("""{"type":"vstack","children":[
            {"type":"text","content":"Top"},{"type":"spacer"},{"type":"divider"},
            {"type":"hstack","spacing":12,"children":[
            ${texts.joinToString(",") { """{"type":"text","content":"$it","fontSize":17}""" }},
            {"type":"spacer"},{"type":"button","label":"Next Quote","set":{"q":"${'$'}inc"}}]}]}""")).toString()
        val (wDp, hDp) = RenderHarness.viewportFor("medium")
        val density = RuntimeEnvironment.getApplication().resources.displayMetrics.density
        val widthPx = (wDp * density).toInt()
        val heightPx = (hDp * density).toInt()

        for (tree in listOf(
            RenderHarness.render(row("— Albert Einstein the physicist", "Letter to a friend, Princeton 1952"), "medium").tree,
            RenderHarness.render(row("Ann"), "medium").tree,
        )) {
            val btn = spanOf(tree, "Next Quote")
            assertTrue("button drawn: $tree", btn != null && btn[1] - btn[0] > 0)
            assertTrue("button inside the widget: ${btn!!.toList()} of $widthPx", btn[1] <= widthPx)
            // The row hugs its content: the column's spacer keeps the free height above it.
            assertTrue("row at the bottom: ${btn.toList()} of $heightPx", btn[3] > heightPx * 9 / 10)
        }
        // Two long texts share the span: neither is squeezed to a sliver (a word per line).
        val two = RenderHarness.render(row("— Albert Einstein the physicist", "Letter to a friend, Princeton 1952"), "medium").tree
        for (t in listOf("— Albert Einstein the physicist", "Letter to a friend, Princeton 1952")) {
            val s = spanOf(two, t)!!
            assertTrue("$t gets a share: ${s.toList()} of $widthPx", s[1] - s[0] > widthPx / 4)
        }
        val shortOnly = RenderHarness.render(row("Ann"), "medium").tree
        val ann = spanOf(shortOnly, "Ann")!!
        val next = spanOf(shortOnly, "Next Quote")!!
        assertTrue("short text keeps its width at the start: ${ann.toList()}", ann[0] < widthPx / 4 && ann[1] < widthPx / 3)
        assertTrue("spacer pushes the button to the end: ${next.toList()} of $widthPx", next[1] > widthPx * 3 / 4)
    }

    /** Given fixtures for every element group and v2 field, when they render, then each group reaches the dispatcher, nothing is skipped, deep trees are cut and long lists scroll. */
    @Test
    fun renderedTreeHonoursV2Fields() {
        // All six docs groups (layout/text/media/data/interactive/spacing) reach RenderTrace.
        RenderTrace.begin()
        val groups = RenderHarness.render(
            small(
                JSONObject("""{"type":"vstack","spacing":4,"children":[
                  {"type":"text","content":"hi","fontSize":12},
                  {"type":"shape","shapeType":"circle","size":12,"fill":"#00ff00"},
                  {"type":"progress","value":0.4,"total":1,"barStyle":"linear"},
                  {"type":"button","label":"Go","action":"tap"},
                  {"type":"spacer","minLength":6},
                  {"type":"divider"}]}"""),
            ),
            "small",
        )
        assertTrue("empty bitmap", groups.bitmap.width > 0 && groups.bitmap.height > 0)
        val seen = RenderTrace.renderedTypes().toSet()
        val missing = listOf("vstack", "text", "shape", "progress", "button", "spacer", "divider").filter { it !in seen }
        assertTrue("RenderTrace missing $missing — saw $seen (dispatcher drop?)", missing.isEmpty())

        // v2 fixtures: nothing skipped; timer completion text, text styles, controls.
        RenderTrace.begin()
        val progress = RenderHarness.render(fixture("v2-progress"), "small").tree
        assertTrue(texts(progress).toString(), "Done!" in texts(progress))
        for (f in listOf("v2-text", "v2-layout", "v2-controls", "v2-chart", "v2-shapes")) {
            RenderTrace.begin()
            val t = RenderHarness.render(fixture(f), "medium").tree
            assertTrue("$f: ${RenderTrace.skippedJson()}", RenderTrace.skippedJson().length() == 0)
            if (f == "v2-text") assertTrue(texts(t).containsAll(listOf("Under", "Strike", "Italic", "S p a c e")))
            if (f == "v2-controls") {
                // Below API 31 Glance draws compound buttons itself (image + text), no CheckBox.
                if (android.os.Build.VERSION.SDK_INT >= 31) assertTrue(kinds(t).toString(), kinds(t).any { it.contains("CheckBox") })
                assertTrue(texts(t).containsAll(listOf("Bordered", "Go", "Plain", "Off")))
            }
        }

        // Depth guard: too-deep subtrees dropped and reported, shallow siblings kept.
        var node = JSONObject().put("type", "text").put("content", "deep")
        repeat(40) { i ->
            val k = JSONArray().put(node)
            if (i == 39) k.put(JSONObject().put("type", "text").put("content", "top"))
            node = JSONObject().put("type", if (i % 2 == 0) "vstack" else "hstack").put("children", k)
        }
        RenderTrace.begin()
        val deep = texts(RenderHarness.render(small(node), "small").tree)
        assertTrue(deep.toString(), "top" in deep && "deep" !in deep)
        assertTrue(RenderTrace.skippedJson().toString(), RenderTrace.skippedJson().toString().contains("\"depth\""))

        // Switch variant is a compound button.
        val sw = kinds(RenderHarness.render(small(JSONObject().put("type", "toggle").put("variant", "switch").put("isOn", true).put("label", "S")), "small").tree)
        if (android.os.Build.VERSION.SDK_INT >= 31) assertTrue(sw.toString(), sw.any { it.contains("Switch") })

        // Head / middle truncation.
        val long = "abcdefghijklmnopqrstuvwxyz0123456789"
        fun trunc(mode: String) = JSONObject().put("type", "text").put("content", long).put("lineLimit", 1)
            .put("truncationMode", mode).put("frame", JSONObject().put("width", 80))
        val cut = texts(RenderHarness.render(small(JSONObject().put("type", "vstack").put("children", JSONArray().put(trunc("head")).put(trunc("middle")))), "small").tree)
        // Text is measured with Paint: Robolectric measures 0 without NATIVE graphics (API 23).
        if (android.os.Build.VERSION.SDK_INT >= 26) {
            assertTrue(cut.toString(), cut.any { it.startsWith("…") && it.endsWith("9") })
            assertTrue(cut.toString(), cut.any { it.startsWith("a") && it.endsWith("9") && "…" in it })
        }

        // A list scrolls (ListView) only when its rows overflow the large family.
        fun list(rows: Int) = JSONObject().put("version", 1).put(
            "large",
            JSONObject().put("type", "list").put("fontSize", 12).put("spacing", 2).put("padding", 8)
                .put("items", JSONArray((1..rows).map { JSONObject().put("text", "Row $it") })),
        ).toString()
        assertTrue(kinds(RenderHarness.render(list(40), "large").tree).any { it.contains("ListView") })
        assertFalse(kinds(RenderHarness.render(list(20), "large").tree).any { it.contains("ListView") })
    }

    /** Given a vstack and an hstack of 9 children with `spacing` (System / Music presets, large), when they render, then all 9 reach the tree: a Spacer per gap would make 17 Glance children and Glance drops all past 10. */
    @Test
    fun spacedChildrenPastTheGlanceBudgetAllRender() {
        fun stack(type: String) = JSONObject().put("type", type).put("spacing", 10)
            .put("children", JSONArray((1..9).map { JSONObject().put("type", "text").put("content", "c$it").put("fontSize", 8) }))
        for (type in listOf("vstack", "hstack")) {
            val shown = texts(RenderHarness.render(JSONObject().put("large", stack(type)).toString(), "large").tree)
            assertEquals("$type: $shown", (1..9).map { "c$it" }, shown)
        }
    }

    private fun widthOf(node: JSONObject, text: String): Int? {
        if (node.optString("text") == text) return node.getJSONArray("rect").getInt(2)
        val c = node.optJSONArray("children") ?: return null
        for (i in 0 until c.length()) widthOf(c.getJSONObject(i), text)?.let { return it }
        return null
    }

    /** Given an hstack of a `flex` column and a line chart (Crypto preset, medium), when it renders, then the column keeps a visible width: a full-width chart would take the whole row and squeeze the weighted column to 0. */
    @Test
    fun chartBesideAFlexColumnSharesTheRow() {
        val row = JSONObject().put("type", "hstack").put("spacing", 16).put("children", JSONArray()
            .put(JSONObject().put("type", "vstack").put("flex", 1).put("children", JSONArray()
                .put(JSONObject().put("type", "text").put("content", "Bitcoin"))))
            .put(JSONObject().put("type", "chart").put("chartType", "line").put("chartData", JSONArray()
                .put(JSONObject().put("label", "1").put("value", 1)).put(JSONObject().put("label", "2").put("value", 3)))))
        val tree = RenderHarness.render(JSONObject().put("medium", row).toString(), "medium").tree
        assertTrue("Bitcoin width ${widthOf(tree, "Bitcoin")}", (widthOf(tree, "Bitcoin") ?: 0) > 0)
    }

    /** Given line and area charts of 10 → 20 (Crypto preset sets `yMin`), when the bitmap is drawn, then y starts at 0 as on desktop and Swift (the line sits in the upper half), and `yMin` / `yMax` set the scale when given (10 at the bottom). */
    @Test
    @Config(sdk = [35]) // pixels
    fun chartYScaleStartsAtZeroUnlessYMinIsSet() {
        val ctx = RuntimeEnvironment.getApplication()
        fun lowestInk(type: String, extra: JSONObject.() -> Unit = {}): Float {
            val el = JSONObject().put("type", "chart").put("chartType", type).put("tint", "#ff0000").put("showXAxis", false)
                .put("chartData", JSONArray().put(JSONObject().put("label", "a").put("value", 10)).put(JSONObject().put("label", "b").put("value", 20)))
                .apply(extra)
            val bmp = drawChartBitmap(ctx, GlanceInk(ctx), el, 200f, 100f)!!
            val ink = (0 until bmp.height).filter { y -> (0 until bmp.width).any { x -> android.graphics.Color.red(bmp.getPixel(x, y)) > 200 && android.graphics.Color.green(bmp.getPixel(x, y)) < 80 && (bmp.getPixel(x, y) ushr 24) > 100 } }
            return ink.last().toFloat() / bmp.height
        }
        val line = lowestInk("line")
        assertTrue("line from 0: lowest ink at $line of the height", line < 0.6f)
        assertTrue("line, yMin 10: lowest ink at ${lowestInk("line") { put("yMin", 10) }}", lowestInk("line") { put("yMin", 10) } > 0.85f)
        assertTrue("line, yMax 40: lowest ink at ${lowestInk("line") { put("yMax", 40) }}", lowestInk("line") { put("yMax", 40) } < 0.85f)
        // An area fills down to its baseline either way; its top edge follows the scale.
        val area = lowestInk("area") { put("yMin", 10) }
        assertTrue("area, yMin 10: lowest ink at $area", area > 0.85f)
    }

    /** Given an hstack of a column holding a progress bar and a column of buttons (probe, medium), when it renders, then the buttons keep a visible width: the bar's fillMaxWidth would make its column take the whole row. */
    @Test
    fun columnWithABarSharesTheRow() {
        fun col(vararg kids: JSONObject) = JSONObject().put("type", "vstack").put("children", JSONArray(kids.toList()))
        val row = JSONObject().put("type", "hstack").put("spacing", 8).put("children", JSONArray()
            .put(col(JSONObject().put("type", "text").put("content", "Left"), JSONObject().put("type", "progress").put("value", 0.5)))
            .put(col(JSONObject().put("type", "text").put("content", "Right"))))
        val tree = RenderHarness.render(JSONObject().put("medium", row).toString(), "medium").tree
        assertTrue("Right width ${widthOf(tree, "Right")}", (widthOf(tree, "Right") ?: 0) > 0)
    }

    /** Given shape, image and button IR the Apple renderers draw, when the Android bitmaps are baked, then "transparent" stays clear, strokes are dp, image clips hold without a view outline, a bar fills its width and transport glyphs map to icons. */
    @Test
    @Config(sdk = [26, 31, 34, 35]) // pixels: Robolectric NATIVE graphics starts at API 26
    fun bakedShapesMatchApple() {
        val ctx = androidx.test.core.app.ApplicationProvider.getApplicationContext<android.content.Context>()
        val d = ctx.resources.displayMetrics.density
        assertEquals(0, parseColor(ctx, "transparent")!!.toArgb() ushr 24)

        // flex-stroke-grid B: transparent circle with a 3 pt stroke → clear centre, stroke ≥ 3 dp.
        val ring = drawShapeBitmap(ctx, GlanceInk(ctx), JSONObject("""{"shapeType":"circle","fill":"transparent","stroke":"#38bdf8","strokeWidth":3}"""), 36)!!
        assertEquals(0, ring.getPixel(ring.width / 2, ring.height / 2) ushr 24)
        assertTrue("stroke drawn in dp", ring.getPixel(ring.width / 2, (2.5f * d).toInt()) ushr 24 > 0)

        // image-sources Data: circle clip baked → corner clear, centre opaque.
        val src = android.graphics.Bitmap.createBitmap(4, 4, android.graphics.Bitmap.Config.ARGB_8888).apply { eraseColor(android.graphics.Color.RED) }
        val clipped = clipImageBitmap(ctx, JSONObject("""{"size":32,"contentMode":"fill","clipShape":"circle"}"""), src)
        assertEquals(0, clipped.getPixel(0, 0) ushr 24)
        assertEquals(android.graphics.Color.RED, clipped.getPixel(clipped.width / 2, clipped.height / 2))
        assertTrue("no clip → source as is", clipImageBitmap(ctx, JSONObject("""{"size":32}"""), src) === src)

        // Linear bar: track to the right edge, fill to the fraction.
        val bar = drawBarBitmap(android.graphics.Color.GREEN, android.graphics.Color.GRAY, 50, 200, 12)
        assertEquals(android.graphics.Color.GREEN, bar.getPixel(60, 6))
        assertEquals(android.graphics.Color.GRAY, bar.getPixel(150, 6))

        assertEquals(android.R.drawable.ic_media_previous, mediaIconRes("\u23ee"))
        assertEquals(android.R.drawable.ic_media_pause, mediaIconRes("\u23f8"))
        assertEquals(android.R.drawable.ic_media_next, mediaIconRes("\u23ed"))
        assertNull(mediaIconRes("Go"))
    }

    private fun topOf(node: JSONObject, text: String, y: Int = 0): Int? {
        val top = y + node.getJSONArray("rect").getInt(1)
        if (node.optString("text") == text) return top
        val c = node.optJSONArray("children") ?: return null
        for (i in 0 until c.length()) topOf(c.getJSONObject(i), text, top)?.let { return it }
        return null
    }

    /** Given a bordered, rounded vstack followed by a text (large), when it renders, then the box keeps its content's height (the baked border bitmap does not stretch it to the slot) and the border is still drawn along its edge. */
    @Test
    @Config(sdk = [26, 31, 34, 35]) // pixels: Robolectric NATIVE graphics starts at API 26
    fun chromeBitmapDoesNotStretchItsBox() {
        val boxed = JSONObject().put("type", "vstack").put("border", JSONObject().put("color", "#22c55e").put("width", 2))
            .put("cornerRadius", 8).put("padding", 4)
            .put("children", JSONArray().put(JSONObject().put("type", "text").put("content", "inside")))
        val el = JSONObject().put("type", "vstack").put("children", JSONArray().put(boxed)
            .put(JSONObject().put("type", "text").put("content", "after")))
        val r = RenderHarness.render(JSONObject().put("large", el).toString(), "large")
        val inside = topOf(r.tree, "inside")!!
        val after = topOf(r.tree, "after")!!
        val d = RuntimeEnvironment.getApplication().resources.displayMetrics.density
        assertTrue("bordered box grew: inside@$inside after@$after", after - inside < 40 * d)
        // Border: green along the box's left edge, beside the text row.
        val y = inside + (4 * d).toInt()
        val green = (0 until (6 * d).toInt()).map { r.bitmap.getPixel(it, y) }
            .any { android.graphics.Color.green(it) > 150 && android.graphics.Color.red(it) < 100 && (it ushr 24) > 200 }
        assertTrue("border not drawn at y=$y", green)
    }

    /** Given a bordered box followed by a button (the API 26 bundled default), when the RemoteViews apply, then they apply on every API (a RemoteViews action finds its view by id in the whole tree, so the box's content must not reuse the outer ids: "RelativeLayout doesn't have method: setHeight(int)"), and the box's fill is drawn at its content's size. */
    @Test
    fun chromeBoxBeforeAButtonApplies() {
        val solid = "#0b3b1a"
        val gradient = JSONObject().put("colors", JSONArray().put(solid).put(solid))
        for (bg in listOf<Any>(solid, gradient)) {
            val boxed = JSONObject().put("type", "vstack").put("border", JSONObject().put("color", "#22c55e").put("width", 2))
                .put("background", bg).put("cornerRadius", 10).put("padding", 8)
                .put("children", JSONArray().put(JSONObject().put("type", "hstack").put("spacing", 4).put("children", JSONArray()
                    .put(JSONObject().put("type", "text").put("content", "inside"))
                    .put(JSONObject().put("type", "timer").put("counting", "down")
                        .put("targetDate", java.time.Instant.now().plusSeconds(600).toString())))))
            val el = JSONObject().put("type", "vstack").put("spacing", 8).put("children", JSONArray().put(boxed)
                .put(JSONObject().put("type", "button").put("label", "Tap").put("action", "a")))
            val r = RenderHarness.render(JSONObject().put("medium", el).toString(), "medium")
            assertTrue(texts(r.tree).toString(), texts(r.tree).containsAll(listOf("inside", "Tap")))
            if (android.os.Build.VERSION.SDK_INT < 26) continue // pixels: Robolectric NATIVE graphics starts at API 26
            val x = r.bitmap.width / 2
            val fill = (0 until r.bitmap.height).count { y -> r.bitmap.getPixel(x, y) == 0xFF0B3B1A.toInt() }
            val d = RuntimeEnvironment.getApplication().resources.displayMetrics.density
            assertTrue("$bg: box fill rows at x=$x: $fill", fill > 10 * d && fill < 60 * d)
            if (bg != solid) continue
            // Solid border: 2 dp top and bottom, whatever the box height.
            val edge = (0 until r.bitmap.height).count { y -> r.bitmap.getPixel(x, y) == 0xFF22C55E.toInt() }
            assertTrue("border rows at x=$x: $edge", edge >= (3.5f * d).toInt() && edge <= (4.5f * d).toInt() + 1)
        }
    }

    /** Given the sizes a real launcher reports (Mi A2, Launcher3, 5-column grid: 4×4 is 285×444 dp portrait, 516×247 landscape), when the family is chosen, then 4×4 is large in portrait, the short landscape slot medium, 4×2 medium and 2×2 small; a placement's reported size uses the portrait slot (min width × max height). */
    @Test
    fun familyFollowsTheLauncherGrid() {
        assertEquals("large", TauriGlanceWidget.familyFor(285.09f, 443.64f))
        assertEquals("medium", TauriGlanceWidget.familyFor(516.36f, 247.27f))
        assertEquals("medium", TauriGlanceWidget.familyFor(285.09f, 205f))
        assertEquals("medium", TauriGlanceWidget.familyFor(500f, 280f)) // tablet 4×2: wide, not large
        assertEquals("small", TauriGlanceWidget.familyFor(134f, 205f))
        val o = android.os.Bundle().apply {
            putInt(android.appwidget.AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, 285)
            putInt(android.appwidget.AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, 247)
            putInt(android.appwidget.AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, 516)
            putInt(android.appwidget.AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, 443)
        }
        assertEquals("large", placementFamily(o))
    }

    /** Given countdown timers (Traffic Light), when one has already ended, then it holds at zero or shows `completedText` instead of counting below zero; when one is running, then a redraw is scheduled at its end. */
    @Test
    fun countdownHoldsAtZeroAndRedrawsAtItsEnd() {
        val now = System.currentTimeMillis() / 1000 * 1000
        fun timer(at: Long, extra: JSONObject.() -> Unit = {}) =
            JSONObject().put("type", "timer").put("targetDate", java.time.Instant.ofEpochMilli(at).toString()).apply(extra)
        fun shown(el: JSONObject) = texts(RenderHarness.render(small(el), "small").tree)

        assertEquals(listOf("00:00"), shown(timer(now - 5_000)))
        assertEquals(listOf("0:00:00"), shown(timer(now - 5_000) { put("showHours", true) }))
        assertEquals(listOf("Go!"), shown(timer(now - 5_000) { put("completedText", "Go!") }))

        val am = RuntimeEnvironment.getApplication().getSystemService(android.app.AlarmManager::class.java)
        shown(timer(now + 60_000))
        assertEquals(now + 59_000, org.robolectric.Shadows.shadowOf(am).peekNextScheduledAlarm()?.triggerAtMs)
    }

    /** Given a countdown on screen while the app process lives (Traffic Light, 1–3 s phases), when it reaches its last second, then the widget has already redrawn it as a static 00:00, so the Chronometer never gets to "−00:01". */
    @Test
    fun liveCountdownRedrawsBeforeItGoesNegative() {
        fun timer(at: Long, extra: JSONObject.() -> Unit = {}) =
            JSONObject().put("type", "timer").put("targetDate", java.time.Instant.ofEpochMilli(at).toString()).apply(extra)
        fun render(el: JSONObject) = RenderHarness.render(small(el), "small").tree

        // Last second: static zero (completedText only once the end passed), no Chronometer.
        val last = render(timer(System.currentTimeMillis() + 500))
        assertEquals(listOf("00:00"), texts(last))
        assertFalse(kinds(last).contains("Chronometer"))
        assertEquals(listOf("00:00"), texts(render(timer(System.currentTimeMillis() + 500) { put("completedText", "Go!") })))

        // Running: an in-process redraw lands at the start of the last second.
        val looper = org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper())
        looper.idleFor(java.time.Duration.ofSeconds(2)) // the completedText redraw above
        var redraws = 0
        val saved = WidgetScheduler.redraw
        WidgetScheduler.redraw = { redraws++ }
        try {
            render(timer(System.currentTimeMillis() + 10_000))
            looper.idleFor(java.time.Duration.ofMillis(8_500))
            assertEquals(0, redraws)
            looper.idleFor(java.time.Duration.ofMillis(1_000))
            assertEquals(1, redraws)
        } finally {
            WidgetScheduler.redraw = saved
        }
    }

    private fun deepestBottom(node: JSONObject, y: Int = 0): Int {
        val r = node.getJSONArray("rect")
        val top = y + r.getInt(1)
        val kids = node.optJSONArray("children") ?: return if (r.getInt(3) > 0) top + r.getInt(3) else 0
        return (0 until kids.length()).maxOfOrNull { deepestBottom(kids.getJSONObject(it), top) } ?: (top + r.getInt(3))
    }

    /** Given the Traffic Light preset (large), when it renders at the large size, then all of its content fits the widget: nothing is laid out below the bottom edge. */
    @Test
    @Config(sdk = [35])
    fun trafficLightLargeFits() {
        val r = RenderHarness.render(File(RenderHarness.fixturesRoot(), "presets/traffic-light.json").readText(), "large")
        val bottom = deepestBottom(r.tree)
        assertTrue("content ends at $bottom px, widget is ${r.bitmap.height} px", bottom <= r.bitmap.height)
    }
}
