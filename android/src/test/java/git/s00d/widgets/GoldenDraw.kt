package git.s00d.widgets

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import org.json.JSONObject
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File

/**
 * The bitmap drawing code moved to `android/core` (ADR 0014 step 1) draws the same pixels as
 * before the move: every chart type, canvas commands, gauge, progress, shapes, baked chrome,
 * glyphs and a clipped image, day and night, compared byte for byte with the PNGs recorded from
 * the pre-move code (`tests/golden/android-jvm/<os>/draw.*.png`; `-PupdateSnapshots=true` records).
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w411dp-h891dp-xxhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class GoldenDraw {
    private val ctx: Context get() = RuntimeEnvironment.getApplication()

    private fun j(s: String) = JSONObject(s)

    private fun cases(ctx: Context): List<Pair<String, () -> Bitmap?>> = listOf(
        "chart-bar" to { drawChartBitmap(ctx, GlanceInk(ctx), j("""{"chartType":"bar","tint":"accent","chartData":[{"label":"a","value":3},{"label":"b","value":7},{"label":"c","value":-2}]}"""), 160f, 80f) },
        "chart-line-series" to { drawChartBitmap(ctx, GlanceInk(ctx), j("""{"chartType":"line","showLegend":true,"showYAxis":true,"interpolation":"monotone","chartData":[{"label":"m","value":1,"series":"x"},{"label":"t","value":4,"series":"x"},{"label":"w","value":2,"series":"x"},{"label":"m","value":3,"series":"y","color":"systemRed"},{"label":"t","value":1,"series":"y"},{"label":"w","value":5,"series":"y"}]}"""), 200f, 100f) },
        "chart-area-step" to { drawChartBitmap(ctx, GlanceInk(ctx), j("""{"chartType":"area","interpolation":"step","tint":"#22c55e","yMin":0,"yMax":10,"chartData":[{"value":2},{"value":6},{"value":4}]}""")) },
        "chart-point" to { drawChartBitmap(ctx, GlanceInk(ctx), j("""{"chartType":"point","tint":{"light":"#0000ff","dark":"#ffff00"},"chartData":[{"label":"p","value":2},{"label":"q","value":9}]}"""), 120f, 60f) },
        "chart-pie-donut" to { drawChartBitmap(ctx, GlanceInk(ctx), j("""{"chartType":"pie","innerRadius":0.5,"background":"systemBackground","showLegend":true,"frame":{"width":90},"chartData":[{"label":"a","value":1,"color":"systemBlue"},{"label":"b","value":2,"color":"systemOrange"}]}""")) },
        "canvas" to { drawCanvasBitmap(ctx, GlanceInk(ctx), j("""{"width":120,"height":80,"background":"secondarySystemBackground","elements":[
            {"draw":"circle","cx":20,"cy":20,"r":12,"fill":"accent","stroke":"#000","strokeWidth":2},
            {"draw":"line","x1":0,"y1":70,"x2":120,"y2":10,"stroke":"systemRed","strokeWidth":3},
            {"draw":"rect","x":50,"y":10,"width":30,"height":20,"cornerRadius":4,"fill":"#ff00ff80","stroke":"label"},
            {"draw":"arc","cx":95,"cy":55,"r":15,"startAngle":0,"endAngle":270,"stroke":"systemGreen","strokeWidth":4},
            {"draw":"text","x":5,"y":78,"content":"Hi","fontSize":10,"color":"label"},
            {"draw":"path","d":"M10 40 L30 60 Q40 30 60 60 Z","fill":"#3b82f6","stroke":"#111111"}]}""")) },
        "gauge" to { drawGaugeBitmap(ctx, GlanceInk(ctx), j("""{"type":"gauge","value":0.4,"label":"CPU","minLabel":"0","maxLabel":"100","tint":"systemPurple"}"""), 40) },
        "progress-circular" to { drawProgressBitmap(ctx, GlanceInk(ctx), j("""{"barStyle":"circular","tint":"accent","thickness":4,"frame":{"width":48}}"""), 65) },
        "progress-linear" to { drawProgressBitmap(ctx, GlanceInk(ctx), j("""{"tint":"#f97316","trackColor":"separator"}"""), 30) },
        "bar-colors" to { barColors(GlanceInk(ctx), j("""{"tint":"systemTeal"}""")).let { (t, k) -> drawBarBitmap(t, k, 50, 100, 10) } },
        "shape-circle-stroke" to { drawShapeBitmap(ctx, GlanceInk(ctx), j("""{"shapeType":"circle","fill":"transparent","stroke":"#38bdf8","strokeWidth":3}"""), 36) },
        "shape-rounded-frame" to { drawShapeBitmap(ctx, GlanceInk(ctx), j("""{"shapeType":"roundedRectangle","fill":"accent","cornerRadius":8}"""), 30, 80f, 30f) },
        "shape-capsule" to { drawShapeBitmap(ctx, GlanceInk(ctx), j("""{"shapeType":"capsule","fill":{"light":"#123456","dark":"#abcdef"}}"""), 20) },
        "chrome-linear" to { buildStyleChromeBitmap(ctx, GlanceInk(ctx), j("""{"cornerRadius":12,"frame":{"width":120,"height":60},"background":{"stops":[{"color":"accent","location":0.2},{"color":"#ef4444","location":0.9}],"startPoint":{"x":0,"y":0},"endPoint":{"x":1,"y":1}}}""")) },
        "chrome-radial-border" to { buildStyleChromeBitmap(ctx, GlanceInk(ctx), j("""{"cornerRadius":8,"frame":{"width":80,"height":80},"background":{"gradientType":"radial","colors":["#ffffff","#000000"]},"border":{"width":2,"color":"systemRed"}}""")) },
        "chrome-shadow" to { buildStyleChromeBitmap(ctx, GlanceInk(ctx), j("""{"cornerRadius":6,"frame":{"width":90,"height":40},"background":"systemBackground","shadow":{"radius":6,"y":3}}""")) },
        "glyph-star-fill" to { drawSystemIconBitmap(ctx, "star.fill", 32, 0xFF336699.toInt()) },
        "glyph-unknown" to { drawSystemIconBitmap(ctx, "no.such.symbol", 32, 0xFF000000.toInt()) },
        "check-circle" to { drawCheckCircleBitmap(ctx, true, 0xFF22AA55.toInt(), 24) },
        "image-clip" to { decodeBase64Bitmap(PNG_2X2, 64)?.let { clipImageBitmap(ctx, j("""{"size":32,"contentMode":"fill","clipShape":"circle"}"""), it) } },
    )

    private fun check(suffix: String) {
        // Per host OS: Skia's arc coverage differs between x86_64 Linux and arm64 macOS
        // (chart-pie-donut), so one PNG set cannot match both bit for bit.
        val name = System.getProperty("os.name").lowercase()
        val os = when { "mac" in name -> "macos"; "win" in name -> "windows"; else -> "linux" }
        val root = File(System.getProperty("fixtures.root")!!).parentFile.resolve("golden/android-jvm/$os")
        // Drawn pixels of a failed case, inside the reports CI uploads (record them from there).
        val actual = File("build/reports/tests/golden-actual/android-jvm/$os")
        val record = System.getProperty("update.snapshots") in setOf("true", "1")
        root.mkdirs()
        val failed = mutableListOf<String>()
        for ((case, draw) in cases(ctx)) {
            val bmp = draw()
            assertNotNull(case, bmp)
            val file = root.resolve("draw.$case.$suffix.png")
            if (record) {
                file.outputStream().use { bmp!!.compress(Bitmap.CompressFormat.PNG, 100, it) }
                continue
            }
            if (file.exists() && same(BitmapFactory.decodeFile(file.path), bmp!!)) continue
            failed += if (file.exists()) case else "$case (missing)"
            actual.mkdirs()
            actual.resolve(file.name).outputStream().use { bmp!!.compress(Bitmap.CompressFormat.PNG, 100, it) }
        }
        assertTrue("pixels changed ($os, actual in $actual; -PupdateSnapshots=true records): $failed", failed.isEmpty())
    }

    private fun same(a: Bitmap, b: Bitmap): Boolean {
        if (a.width != b.width || a.height != b.height) return false
        val pa = IntArray(a.width * a.height).also { a.getPixels(it, 0, a.width, 0, 0, a.width, a.height) }
        val pb = IntArray(b.width * b.height).also { b.getPixels(it, 0, b.width, 0, 0, b.width, b.height) }
        return pa.contentEquals(pb)
    }

    /** Given the drawing inputs of every bitmap kind, when drawn on a day launcher, then each bitmap equals its pre-move golden. */
    @Test
    fun dayPixelsUnchanged() = check("day")

    /** Given the same inputs, when drawn on a night launcher (resource colours switch), then each bitmap equals its pre-move golden. */
    @Test
    @Config(qualifiers = "+night")
    fun nightPixelsUnchanged() = check("night")

    private companion object {
        /** 2×2 opaque PNG (red, green / blue, white). */
        const val PNG_2X2 = "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEklEQVR4nGP4z8DAAMIM/4EAAB/uBfsL2WiLAAAAAElFTkSuQmCC"
    }
}
