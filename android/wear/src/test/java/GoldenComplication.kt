package git.s00d.widgets

import android.app.PendingIntent
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.drawable.Icon
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationText
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.LongTextComplicationData
import androidx.wear.watchface.complications.data.MonochromaticImageComplicationData
import androidx.wear.watchface.complications.data.NoDataComplicationData
import androidx.wear.watchface.complications.data.RangedValueComplicationData
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.data.SmallImageComplicationData
import git.s00d.widgets.wear.Placement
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
import java.time.Instant
import java.util.concurrent.Executor

/**
 * The complication map (ADR 0014 §8) over the shared `tests/fixtures/complication` vectors:
 * each fixture resolved as the watch does, built as each of the five types, dumped as text
 * (`tests/expected/wear-complication/<case>.<TYPE>.txt`) with its icons as pixel goldens
 * (`tests/golden/wearos/complication.<case>.<TYPE>.<mono|small>.png`); `-PupdateSnapshots=true` records.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "xhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GoldenComplication {
    private val repo = File(System.getProperty("repo.root") ?: "../..")
    private val expected = File(repo, "tests/expected/wear-complication")
    private val golden = File(repo, "tests/golden/wearos")
    private val update = System.getProperty("update.snapshots") == "true"
    private val types = listOf(
        ComplicationType.SHORT_TEXT, ComplicationType.LONG_TEXT, ComplicationType.RANGED_VALUE,
        ComplicationType.MONOCHROMATIC_IMAGE, ComplicationType.SMALL_IMAGE,
    )

    private fun bitmap(icon: Icon): Bitmap {
        val ctx = org.robolectric.RuntimeEnvironment.getApplication()
        val d = icon.loadDrawable(ctx)!!
        val b = Bitmap.createBitmap(d.intrinsicWidth.coerceAtLeast(1), d.intrinsicHeight.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
        d.setBounds(0, 0, b.width, b.height)
        d.draw(Canvas(b))
        return b
    }

    private fun same(a: Bitmap, b: Bitmap): Boolean {
        if (a.width != b.width || a.height != b.height) return false
        val pa = IntArray(a.width * a.height).also { a.getPixels(it, 0, a.width, 0, 0, a.width, a.height) }
        val pb = IntArray(b.width * b.height).also { b.getPixels(it, 0, b.width, 0, 0, b.width, b.height) }
        return pa.contentEquals(pb)
    }

    private fun tap(pi: PendingIntent?): String {
        pi ?: return "none"
        val i = shadowOf(pi).savedIntent
        return i.data?.toString() ?: "${i.component?.className} ${i.extras?.keySet()?.sorted()?.associateWith { i.extras!!.get(it) }}"
    }

    /** Text of [data] plus its icons by name. */
    private fun dump(data: ComplicationData): Pair<String, Map<String, Icon>> {
        val res = org.robolectric.RuntimeEnvironment.getApplication().resources
        fun t(c: ComplicationText?) = c?.getTextAt(res, Instant.EPOCH)?.toString() ?: "null"
        val sb = StringBuilder("type: ${data.type}\n")
        val icons = LinkedHashMap<String, Icon>()
        when (data) {
            is ShortTextComplicationData -> {
                sb.append("text: ${t(data.text)}\ntitle: ${t(data.title)}\n")
                data.monochromaticImage?.let { icons["mono"] = it.image }
            }
            is LongTextComplicationData -> {
                sb.append("text: ${t(data.text)}\ntitle: ${t(data.title)}\n")
                data.monochromaticImage?.let { icons["mono"] = it.image }
                data.smallImage?.let { icons["small"] = it.image; sb.append("smallType: ${it.type}\n") }
            }
            is RangedValueComplicationData -> {
                sb.append("value: ${data.value} [${data.min}..${data.max}]\ntext: ${t(data.text)}\ntitle: ${t(data.title)}\n")
                data.monochromaticImage?.let { icons["mono"] = it.image }
            }
            is MonochromaticImageComplicationData -> icons["mono"] = data.monochromaticImage.image
            is SmallImageComplicationData -> {
                icons["small"] = data.smallImage.image
                sb.append("smallType: ${data.smallImage.type}\n")
            }
            is NoDataComplicationData -> {}
            else -> sb.append("unexpected\n")
        }
        if (data !is NoDataComplicationData) {
            sb.append("description: ${data.getContentDescription(org.robolectric.RuntimeEnvironment.getApplication())?.getTextAt(res, 0L)}\n")
            sb.append("tap: ${tap(data.tapAction)}\n")
        }
        icons.forEach { (k, v) -> val b = bitmap(v); sb.append("$k: ${b.width}x${b.height}\n") }
        return sb.toString() to icons
    }

    /** Given each fixture and type, when built, then the dump and the icon pixels equal the recorded ones. */
    @Test
    fun everyFixtureAsEveryType() {
        val rig = WearRig("w")
        val runtime = WatchRuntime.start(rig.ctx, rig.net.link("w"), Executor { it.run() }, rig.clock::now)
        val p = Placement("group.e2e.complication", "w", null)
        val files = File(repo, "tests/fixtures/complication").listFiles { f -> f.name.endsWith(".json") }!!.sortedBy { it.name }
        assertTrue(files.size >= 5)
        val failures = mutableListOf<String>()
        for (f in files) {
            val c = JSONObject(f.readText())
            val config = c.getJSONObject("config")
            val x = c.getJSONObject("ctx")
            val ctx = Resolve.Context(
                0, x.optString("locale"), if (x.has("instance")) x.getString("instance") else null,
                Resolve.mergeData(listOf(config.opt("data"), x.opt("data"))),
                Resolve.mergeData(listOf(config.opt("state"), x.opt("state"))), x.opt("env"),
            )
            val slot = Resolve.complication(config, ctx)
            val case = f.name.removeSuffix(".json")
            for (type in types) {
                val (text, icons) = dump(runtime.complication.data(type, p, slot) { null })
                val file = File(expected, "$case.$type.txt")
                if (update) {
                    file.parentFile.mkdirs(); file.writeText(text)
                } else if (!file.isFile || file.readText() != text) failures += "$case.$type: dump differs"
                for ((k, icon) in icons) {
                    val png = File(golden, "complication.$case.$type.$k.png")
                    val b = bitmap(icon)
                    if (update) {
                        png.parentFile.mkdirs()
                        FileOutputStream(png).use { b.compress(Bitmap.CompressFormat.PNG, 100, it) }
                    } else if (!png.isFile || !same(BitmapFactory.decodeFile(png.path), b)) failures += "${png.name}: pixels differ"
                }
            }
        }
        assertEquals(failures.joinToString("\n"), 0, failures.size)
    }
}
