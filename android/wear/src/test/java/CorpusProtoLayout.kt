package git.s00d.widgets

import android.content.Context
import android.graphics.Bitmap
import androidx.test.core.app.ApplicationProvider
import androidx.wear.protolayout.LayoutElementBuilders
import git.s00d.widgets.wear.Blobs
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.ProtoLayoutRender
import git.s00d.widgets.wear.Raster
import git.s00d.widgets.wear.WatchApp
import git.s00d.widgets.wear.WearSurfaces
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream
import java.io.File

/**
 * The ProtoLayout mapping (ADR 0014 §7.1) as layout dumps: every `tests/cases` case with a
 * `small` layout and every JSON file of `tests/fixtures/wear` → resolve (`wearos`, `small`, a fixed
 * clock) → [ProtoLayoutRender] → the layout proto as text, its inline images (named by order, WxH) and
 * the trace, compared with `tests/expected/wear-layout/<case>.txt`
 * (`-PupdateSnapshots=true` records).
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w227dp-h227dp-round-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class CorpusProtoLayout {
    private val ctx: Context = ApplicationProvider.getApplicationContext()
    private val repo = File(System.getProperty("repo.root") ?: "../..")
    private val expected = File(repo, "tests/expected/wear-layout")
    private val update = System.getProperty("update.snapshots") == "true"
    private val now = 1_765_100_000_000L
    private val g = "group.e2e.layout"

    private fun png(rgba: Int): ByteArray {
        val b = Bitmap.createBitmap(8, 8, Bitmap.Config.ARGB_8888).apply { eraseColor(rgba) }
        return ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Blob bytes the phone would have sent for the fixtures' image refs. */
    private val blobs = mapOf(
        Blobs.IMAGE_ASSET + "logo" to png(0xFF00FF00.toInt()),
        Blobs.IMAGE_URL + "https://img.example.com/y.png" to png(0xFF0000FF.toInt()),
    )

    private fun cases(): List<Pair<String, String>> {
        val out = mutableListOf<Pair<String, String>>()
        File(repo, "tests/cases").listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }.forEach { f ->
            val c = JSONObject(f.readText())
            val fixture = File(repo, "tests/fixtures/${c.getString("fixture")}.json")
            if (!fixture.isFile) return@forEach
            val config = JSONObject(fixture.readText())
            if (config.optJSONObject("small") == null) return@forEach
            out += "case-" + f.name.removeSuffix(".json") to fixture.readText()
        }
        File(repo, "tests/fixtures/wear").listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }.forEach { f ->
            out += "wear-" + f.name.removeSuffix(".json") to f.readText()
        }
        return out
    }

    private fun dump(name: String, config: String): String {
        val trace = mutableListOf<String>()
        val raster = Raster(ctx, { blobs[it] }, trace = { t, m -> trace += "$t: $m" })
        val p = Placement(g, "w", null)
        val maps = mapOf(g to mapOf("config:w" to config))
        val el = WearSurfaces.layout(maps, null, p, "small", now, "en-US") ?: return "no layout\n"
        val scope = ProtoLayoutRender.Scope(227f, 227f, p, raster, "app.example" to WatchApp.WATCH_ACTIVITY, now, trace = { t, m -> trace += "$t: $m" })
        val root = ProtoLayoutRender(scope).render(el)
        // Image ids are the PNG bytes' sha, and the PNG encoder's bytes differ by host OS:
        // the dump names them by order instead (pixels are GoldenTile's).
        val names = raster.images.values.mapIndexed { i, im -> im.id to "image$i" }
        var proto = root.toLayoutElementProto().toString()
            .lines().filterNot { it.startsWith("# ") }.joinToString("\n").trim()
        names.forEach { (id, n) -> proto = proto.replace(id, n) }
        val sb = StringBuilder()
        sb.append("# layout\n").append(proto).append("\n# images\n")
        raster.images.values.forEach { im -> sb.append("${names.first { it.first == im.id }.second} ${im.wPx}x${im.hPx}\n") }
        sb.append("# trace\n")
        trace.distinct().forEach { t -> sb.append(names.fold(t) { a, (id, n) -> a.replace(id, n) }).append('\n') }
        return sb.toString()
    }

    @Test
    fun everyCaseMapsToItsDump() {
        val failures = mutableListOf<String>()
        val all = cases()
        assertTrue("cases found", all.size > 20)
        for ((name, config) in all) {
            val got = dump(name, config)
            val file = File(expected, "$name.txt")
            if (update) {
                file.parentFile.mkdirs()
                file.writeText(got)
                continue
            }
            if (!file.isFile) failures += "$name: no dump (record with -PupdateSnapshots=true)"
            else if (file.readText() != got) failures += "$name: dump differs"
        }
        assertEquals(failures.joinToString("\n"), 0, failures.size)
    }
}
