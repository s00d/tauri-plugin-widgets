package git.s00d.widgets

import android.app.Activity
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Path
import android.os.Looper
import android.view.View
import git.s00d.widgets.wear.PlacementPickerActivity
import git.s00d.widgets.wear.TauriWatchActivity
import git.s00d.widgets.wear.TileSurface
import git.s00d.widgets.wear.WatchApp
import git.s00d.widgets.wear.WatchRuntime
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File
import java.io.FileOutputStream

/**
 * Pixel goldens of the watch app and the placement picker on a round 454 px screen
 * (ADR 0014 §10.3) → `tests/golden/wearos/app.<case>.png`, `picker.png`
 * (`-PupdateSnapshots=true` records). The first screen of each, round-clipped.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w227dp-h227dp-round-xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GoldenWatchApp {
    private val repo = File(System.getProperty("repo.root") ?: "../..")
    private val golden = File(repo, "tests/golden/wearos")
    private val update = System.getProperty("update.snapshots") == "true"
    private val g = "group.e2e.layout"
    private val px = 454

    private fun shot(act: Activity): Bitmap {
        shadowOf(Looper.getMainLooper()).idle()
        val v = act.window.decorView
        val spec = View.MeasureSpec.makeMeasureSpec(px, View.MeasureSpec.EXACTLY)
        v.measure(spec, spec)
        v.layout(0, 0, px, px)
        val b = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888)
        val c = Canvas(b)
        c.clipPath(Path().apply { addCircle(px / 2f, px / 2f, px / 2f, Path.Direction.CW) })
        c.drawColor(0xFF000000.toInt())
        v.draw(c)
        return b
    }

    private fun check(name: String, b: Bitmap, failures: MutableList<String>) {
        val file = File(golden, "$name.png")
        if (update) {
            file.parentFile.mkdirs()
            FileOutputStream(file).use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
        } else if (!file.isFile || !GoldenTile.same(BitmapFactory.decodeFile(file.path), b)) failures += file.name
    }

    /** Given each listed fixture as the only placement, and then all of them, when the app and the picker open, then their first screens equal the recorded pixels. */
    @Test
    fun appAndPicker() {
        val rig = WearRig("w")
        val r = WatchRuntime.start(rig.ctx, rig.net.link("w"), rig.execs.getValue("w"), rig.clock::now)
        rig.useWatch("w", r.mirror)
        val failures = mutableListOf<String>()
        val names = listOf("list", "button-toggle", "progress-circular", "link", "fixed-grid", "dense-grid")
        for (name in names) {
            rig.write(g, "config:w" to File(repo, "tests/fixtures/wear/$name.json").readText())
            rig.settle()
            val act = Robolectric.buildActivity(TauriWatchActivity::class.java, Intent().setClassName(rig.ctx, WatchApp.WATCH_ACTIVITY)).setup().get()
            check("app.$name", shot(act), failures)
        }
        names.forEachIndexed { i, name -> rig.write(g, "config:w$i" to File(repo, "tests/fixtures/wear/$name.json").readText()) }
        rig.settle()
        val picker = Robolectric.buildActivity(PlacementPickerActivity::class.java,
            Intent().setClassName(rig.ctx, WatchApp.PICKER_ACTIVITY).putExtra(WatchApp.EXTRA_SURFACE, TileSurface.SURFACE).putExtra(WatchApp.EXTRA_ID, 1)).setup().get()
        check("picker", shot(picker), failures)
        assertEquals("pixels differ:\n" + failures.joinToString("\n"), 0, failures.size)
    }
}
