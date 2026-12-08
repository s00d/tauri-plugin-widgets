package git.s00d.widgets

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Path
import android.os.Looper
import android.view.View
import android.widget.FrameLayout
import androidx.test.core.app.ApplicationProvider
import androidx.wear.protolayout.LayoutElementBuilders
import androidx.wear.tiles.renderer.TileRenderer
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.TileSurface
import git.s00d.widgets.wear.WatchRuntime
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.io.FileOutputStream
import java.util.concurrent.Executor

/**
 * Pixel goldens of the tile (ADR 0014 §10.3): every case of [CorpusProtoLayout] drawn as the
 * tile would be (`TileSurface.frame`, the `tiles-renderer` inflation) on a round 454 px and a
 * round 384 px screen → `tests/golden/wearos/<os>/tile.<case>.<px>.png` (`-PupdateSnapshots=true`
 * records). Pixels outside the round screen are cleared.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w227dp-h227dp-round-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GoldenTile {
    private val repo = File(System.getProperty("repo.root") ?: "../..")
    // Tiles per host OS: Skia arcs and font fallback differ between x86_64 Linux and arm64
    // macOS (canvas, Unicode cases), so one PNG set cannot match both bit for bit.
    private val os = System.getProperty("os.name").lowercase().let { n ->
        when { "mac" in n -> "macos"; "win" in n -> "windows"; else -> "linux" }
    }
    private val golden = File(repo, "tests/golden/wearos/$os")
    // A failed case's pixels, inside the reports CI uploads (record them from there).
    private val actual = File("build/reports/tests/golden-actual/wearos/$os")
    private val update = System.getProperty("update.snapshots") == "true"
    private val g = "group.e2e.layout"

    companion object {
        /** [frame] inflated by `TileRenderer` into a [px] square and drawn, round-clipped. */
        fun shot(frame: TileSurface.Frame, px: Int): Bitmap {
            val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
            val parent = FrameLayout(ctx)
            val f = TileRenderer(ctx, Executor { it.run() }) { }.inflateAsync(
                LayoutElementBuilders.Layout.fromLayoutElement(frame.root),
                TileSurface.resourcesOf(frame.version, frame.images), parent,
            )
            shadowOf(Looper.getMainLooper()).idle()
            assertTrue("inflated", f.isDone)
            f.get()
            val spec = View.MeasureSpec.makeMeasureSpec(px, View.MeasureSpec.EXACTLY)
            parent.measure(spec, spec)
            parent.layout(0, 0, px, px)
            val b = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
            val c = Canvas(b)
            c.clipPath(Path().apply { addCircle(px / 2f, px / 2f, px / 2f, Path.Direction.CW) })
            c.drawColor(0xFF000000.toInt())
            parent.draw(c)
            return b
        }

        fun same(a: Bitmap, b: Bitmap): Boolean {
            if (a.width != b.width || a.height != b.height) return false
            val pa = IntArray(a.width * a.height).also { a.getPixels(it, 0, a.width, 0, 0, a.width, a.height) }
            val pb = IntArray(b.width * b.height).also { b.getPixels(it, 0, b.width, 0, 0, b.width, b.height) }
            return pa.contentEquals(pb)
        }
    }

    /**
     * The first pixel (x, y) inside the circle but outside the inscribed square that is not the
     * black tile background, or null: the circle cuts nothing. The switch target below the square
     * (bottom centre) is the tile's own and is skipped.
     */
    private fun outsideSquare(b: Bitmap): Pair<Int, Int>? {
        val px = b.width
        val r = px / 2f
        val half = r * TileSurface.ROUND_SAFE + 1f
        val switchHalf = 24 * px / 227f
        for (y in 0 until px) for (x in 0 until px) {
            val dx = x + 0.5f - r
            val dy = y + 0.5f - r
            if (dx * dx + dy * dy > (r - 1) * (r - 1)) continue
            if (kotlin.math.abs(dx) <= half && kotlin.math.abs(dy) <= half) continue
            if (dy > half && kotlin.math.abs(dx) < switchHalf) continue
            if (b.getPixel(x, y) != 0xFF000000.toInt()) return x to y
        }
        return null
    }

    private fun cases(): List<Pair<String, String>> {
        val out = mutableListOf<Pair<String, String>>()
        File(repo, "tests/cases").listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }.forEach { f ->
            val c = JSONObject(f.readText())
            val fixture = File(repo, "tests/fixtures/${c.getString("fixture")}.json")
            if (!fixture.isFile || JSONObject(fixture.readText()).optJSONObject("small") == null) return@forEach
            out += "case-" + f.name.removeSuffix(".json") to fixture.readText()
        }
        File(repo, "tests/fixtures/wear").listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }.forEach { f ->
            out += "wear-" + f.name.removeSuffix(".json") to f.readText()
        }
        return out
    }

    /** Given every case, when drawn as a tile on both round screens, then the pixels equal the recorded ones. */
    @Test
    fun everyCaseOnBothScreens() {
        val rig = WearRig("w")
        val runtime = WatchRuntime.start(rig.ctx, rig.net.link("w"), Executor { it.run() }, rig.clock::now)
        val p = Placement(g, "w", null)
        val failures = mutableListOf<String>()
        val all = cases()
        assertTrue(all.size > 20)
        for ((name, config) in all) {
            val maps = mapOf(g to mapOf("config:w" to config))
            for ((px, dp) in listOf(454 to 227f, 384 to 192f)) {
                val b = shot(runtime.tile.frame(p, maps, dp, dp, 1), px)
                outsideSquare(b)?.let { failures += "$name.$px: drawn outside the inscribed square at $it" }
                val file = File(golden, "tile.$name.$px.png")
                if (update) {
                    file.parentFile.mkdirs()
                    FileOutputStream(file).use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
                } else if (!file.isFile || !same(BitmapFactory.decodeFile(file.path), b)) {
                    failures += file.name
                    actual.mkdirs()
                    FileOutputStream(File(actual, file.name)).use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
                }
            }
        }
        assertEquals("pixels differ ($os, actual in $actual):\n" + failures.joinToString("\n"), 0, failures.size)
    }
}
