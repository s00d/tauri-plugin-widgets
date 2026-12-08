package git.s00d.widgets

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.ProtoLayoutRender
import git.s00d.widgets.wear.Raster
import git.s00d.widgets.wear.WatchApp
import git.s00d.widgets.wear.WearSurfaces
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

/** How [ProtoLayoutRender] sizes and lays out what the tile fits: wrapped text, flexible spacers, lists. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w227dp-h227dp-round-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StoryProtoLayoutFit {
    private val ctx: Context = ApplicationProvider.getApplicationContext()
    private val g = "group.e2e.fit"
    private val p = Placement(g, "w", null)
    private val now = 1_765_100_000_000L

    private fun render(config: String, w: Float = 227f, h: Float = 227f, app: Boolean = false): ProtoLayoutRender =
        ProtoLayoutRender(ProtoLayoutRender.Scope(w, h, p, Raster(ctx, { null }), "app.example" to WatchApp.WATCH_ACTIVITY, now, listAll = app))

    private fun el(config: String) = WearSurfaces.layout(mapOf(g to mapOf("config:w" to config)), null, p, "small", now, "en-US")!!

    private fun dump(config: String, w: Float = 227f, h: Float = 227f) =
        render(config, w, h).render(el(config)).toLayoutElementProto().toString()

    /** Given a long text in a narrow slot, when measured, then it wraps: never wider than the slot, at most 3 lines (or its `lineLimit`). */
    @Test
    fun textWrapsToItsSlot() {
        val long = """{"version":1,"small":{"type":"text","content":"${"x".repeat(60)}","fontSize":14}}"""
        val (w, h) = render(long, 100f).natural(el(long))
        assertTrue("width $w", w <= 100f)
        assertEquals(3 * 14f * ProtoLayoutRender.LINE, h, 0.01f)
        val one = """{"version":1,"small":{"type":"text","content":"${"x".repeat(60)}","fontSize":14,"lineLimit":1}}"""
        assertEquals(14f * ProtoLayoutRender.LINE, render(one, 100f).natural(el(one)).second, 0.01f)
    }

    /** Given a stack with a spacer without `minLength`, when drawn, then the spacer and the stack expand on its axis (as Glance and SwiftUI); a sized spacer does not. */
    @Test
    fun flexibleSpacerExpands() {
        fun row(spacer: String) = """{"version":1,"small":{"type":"hstack","children":[{"type":"text","content":"A"},$spacer,{"type":"text","content":"B"}]}}"""
        val expanded = { d: String -> Regex("expanded_dimension").findAll(d).count() }
        assertTrue(expanded(dump(row("""{"type":"spacer"}"""))) > expanded(dump(row("""{"type":"spacer","minLength":4}"""))))
        val alone = """{"version":1,"small":{"type":"vstack","children":[{"type":"spacer"}]}}"""
        assertTrue("a lone flexible spacer keeps its stack", dump(alone).contains("expanded_dimension"))
    }

    /** Given a flexible spacer in a stack inside a wrapped container (a column in a row), when drawn, then it does not expand: an expanded child of a wrapped parent makes the renderer drop the whole tile (a blank tile, GoldenTile upcoming-payments). */
    @Test
    fun flexibleSpacerStaysInWrappedRoom() {
        val nested = """{"version":1,"small":{"type":"hstack","children":[{"type":"text","content":"A"},{"type":"vstack","children":[{"type":"text","content":"B"},{"type":"spacer"},{"type":"text","content":"C"}]}]}}"""
        assertTrue(dump(nested), !dump(nested).contains("expanded_dimension"))
        assertTrue("the app screen's rows grow: no definite height", !render(alone(), app = true).let { it.render(el(alone())).toLayoutElementProto().toString() }.contains("expanded_dimension"))
    }

    private fun alone() = """{"version":1,"small":{"type":"vstack","children":[{"type":"text","content":"A"},{"type":"spacer"}]}}"""

    /** Given a list of custom rows taller than the tile, when drawn, then it shows the rows that fit less one and "+N" for the rest, as item lists do. */
    @Test
    fun customRowsShowMore() {
        val rows = (1..20).joinToString(",") { """{"type":"text","content":"r$it"}""" }
        val d = dump("""{"version":1,"small":{"type":"list","fontSize":14,"children":[$rows]}}""", h = 60f)
        assertTrue(d, d.contains("\"r1\"") && !d.contains("\"r2\""))
        assertTrue(d, d.contains("+19"))
    }
}
