package git.s00d.widgets

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.LinearGradient
import android.graphics.Matrix
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RadialGradient
import android.graphics.RectF
import android.graphics.Shader
import android.graphics.SweepGradient
import android.graphics.Typeface
import org.json.JSONObject
import java.util.Locale
import kotlin.math.roundToInt
import androidx.compose.ui.graphics.asAndroidPath

/**
 * Bake gradient / border / soft shadow into a bitmap background for Glance
 * (no live gradient brush or shadow APIs). Uses the slot ([slotWDp] x [slotHDp]) when the IR has no frame.
 */
fun buildStyleChromeBitmap(
    context: Context,
    ink: Ink,
    el: JSONObject,
    slotWDp: Float? = null,
    slotHDp: Float? = null,
): Bitmap? {
    val bg = el.opt("background")
    val border = el.optJSONObject("border")
    val shadow = el.optJSONObject("shadow")
    val isGradient = bg is JSONObject && (bg.has("colors") || bg.has("stops"))
    if (!isGradient && border == null && shadow == null) return null

    // A bare gradient is smooth: 1 px per dp, the launcher scales it up (a full-widget
    // gradient at xxhdpi alone is ~5 MB of the RemoteViews bitmap cap). Border and shadow
    // edges stay at screen density.
    val density = if (border == null && shadow == null) 1f else context.resources.displayMetrics.density
    val frame = el.optJSONObject("frame")
    val slotW = slotWDp?.let { (it * density).roundToInt() }
    val slotH = slotHDp?.let { (it * density).roundToInt() }
    val baseW0 = when {
        frame != null && frame.optDouble("width", 0.0) > 0 ->
            frame.optDouble("width").toInt().coerceAtLeast(48)
        slotW != null && slotW > 0 -> slotW.coerceAtLeast(48)
        else -> 200
    }
    val baseH0 = when {
        frame != null && frame.optDouble("height", 0.0) > 0 ->
            frame.optDouble("height").toInt().coerceAtLeast(48)
        slotH != null && slotH > 0 -> slotH.coerceAtLeast(48)
        else -> 200
    }
    // The screen's longer side at most, as [dpToPx]: a 10000 dp frame was a 400 MB bitmap.
    val maxSide = context.resources.displayMetrics.let { maxOf(it.widthPixels, it.heightPixels, 48) }
    val baseW = baseW0.coerceAtMost(maxSide)
    val baseH = baseH0.coerceAtMost(maxSide)
    val shadowPad = if (shadow != null) {
        ((shadow.optDouble("radius", 8.0) + kotlin.math.abs(shadow.optDouble("y", 4.0))).toInt() + 4)
            .coerceIn(4, 24)
    } else 0
    val w = baseW + shadowPad * 2
    val h = baseH + shadowPad * 2
    val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bmp)
    val radius = el.optDouble("cornerRadius", 0.0).toFloat().coerceAtLeast(0f)
    val content = RectF(
        shadowPad.toFloat(),
        shadowPad.toFloat(),
        (w - shadowPad).toFloat(),
        (h - shadowPad).toFloat()
    )

    if (shadow != null) {
        val sx = shadow.optDouble("x", 0.0).toFloat()
        val sy = shadow.optDouble("y", 4.0).toFloat()
        val shadowColor = Colors.argb(shadow.widgetString("color", "rgba(0,0,0,0.35)"), ink.dark)
            ?: 0x59000000
        val shadowRect = RectF(
            content.left + sx,
            content.top + sy,
            content.right + sx,
            content.bottom + sy
        )
        canvas.drawRoundRect(
            shadowRect,
            radius,
            radius,
            Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.FILL
                color = shadowColor
            }
        )
    }

    val fillPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
    when {
        isGradient && bg is JSONObject -> {
            val (stops, positions) = gradientStops(ink, bg) ?: return null
            val pos = positions?.toFloatArray()
            val gType = bg.widgetString("gradientType", "linear").lowercase(Locale.US)
            val sp = bg.optJSONObject("startPoint")
            val ep = bg.optJSONObject("endPoint")
            fillPaint.shader = when {
                gType == "radial" -> {
                    val cx = content.centerX()
                    val cy = content.centerY()
                    val r = maxOf(content.width(), content.height()) / 2f
                    RadialGradient(cx, cy, r.coerceAtLeast(1f), stops.toIntArray(), pos, Shader.TileMode.CLAMP)
                }
                gType == "angular" -> SweepGradient(content.centerX(), content.centerY(), stops.toIntArray(), pos)
                sp != null && ep != null -> LinearGradient(
                    content.left + content.width() * sp.optDouble("x", 0.0).toFloat(),
                    content.top + content.height() * sp.optDouble("y", 0.0).toFloat(),
                    content.left + content.width() * ep.optDouble("x", 0.0).toFloat(),
                    content.top + content.height() * ep.optDouble("y", 1.0).toFloat(),
                    stops.toIntArray(),
                    pos,
                    Shader.TileMode.CLAMP,
                )
                else -> {
                    val dir = bg.widgetString("direction", "topToBottom").lowercase(Locale.US)
                    val (x0, y0, x1, y1) = when (dir) {
                        "bottomtotop" -> listOf(content.left, content.bottom, content.left, content.top)
                        "leadingtotrailing" -> listOf(content.left, content.top, content.right, content.top)
                        "trailingtoleading" -> listOf(content.right, content.top, content.left, content.top)
                        "topleadingtobottomtrailing" -> listOf(content.left, content.top, content.right, content.bottom)
                        "toptrailingtobottomleading" -> listOf(content.right, content.top, content.left, content.bottom)
                        else -> listOf(content.left, content.top, content.left, content.bottom)
                    }
                    LinearGradient(
                        x0, y0, x1, y1,
                        stops.toIntArray(),
                        pos,
                        Shader.TileMode.CLAMP
                    )
                }
            }
            canvas.drawRoundRect(content, radius, radius, fillPaint)
        }
        bg is String -> {
            val c = Colors.argb(bg, ink.dark) ?: return null
            fillPaint.color = c
            canvas.drawRoundRect(content, radius, radius, fillPaint)
        }
        bg is JSONObject && (bg.has("light") || bg.has("dark")) -> {
            val pick = if (ink.dark) {
                bg.widgetString("dark", bg.widgetString("light", ""))
            } else {
                bg.widgetString("light", bg.widgetString("dark", ""))
            }
            val c = Colors.argb(pick, ink.dark) ?: return null
            fillPaint.color = c
            canvas.drawRoundRect(content, radius, radius, fillPaint)
        }
        else -> {
            // border/shadow only — keep transparent fill
        }
    }

    if (border != null) {
        val bw = border.optDouble("width", 1.0).toFloat().coerceAtLeast(1f)
        val bc = Colors.argb(border.widgetString("color", "#FFFFFF"), ink.dark)
            ?: android.graphics.Color.WHITE
        val inset = bw / 2f
        val strokeRect = RectF(
            content.left + inset,
            content.top + inset,
            content.right - inset,
            content.bottom - inset
        )
        canvas.drawRoundRect(
            strokeRect,
            (radius - inset).coerceAtLeast(0f),
            (radius - inset).coerceAtLeast(0f),
            Paint(Paint.ANTI_ALIAS_FLAG).apply {
                style = Paint.Style.STROKE
                strokeWidth = bw
                color = bc
            }
        )
    }
    return bmp
}

/**
 * Gradient colors and optional positions: `stops` (`{color, location}`) replace `colors`.
 * Positions are sorted and clamped to 0…1 (Android shaders need them increasing).
 */
fun gradientStops(ink: Ink, bg: JSONObject): Pair<List<Int>, List<Float>?>? {
    val stopsArr = bg.optJSONArray("stops")
    if (stopsArr != null && stopsArr.length() > 0) {
        val pairs = (0 until stopsArr.length()).mapNotNull { i ->
            val o = stopsArr.optJSONObject(i) ?: return@mapNotNull null
            val c = Colors.argb(o.widgetString("color", ""), ink.dark) ?: return@mapNotNull null
            o.optDouble("location", 0.0).toFloat().coerceIn(0f, 1f) to c
        }.sortedBy { it.first }
        if (pairs.isNotEmpty()) {
            val list = if (pairs.size == 1) pairs + pairs else pairs
            return list.map { it.second } to list.map { it.first }
        }
    }
    val arr = bg.optJSONArray("colors") ?: return null
    val colors = (0 until arr.length()).mapNotNull { Colors.argb(arr.optString(it, ""), ink.dark) }
    if (colors.isEmpty()) return null
    return (if (colors.size == 1) colors + colors else colors) to null
}

private class ChartPt(val value: Float, val color: Int, val explicit: Int?, val label: String, val series: String)

/** Colors for series after the first (which takes `tint`), when a series has no point color. */
private val CHART_PALETTE = intArrayOf(
    0xFF4FC3F7.toInt(), 0xFFF472B6.toInt(), 0xFF34D399.toInt(), 0xFFFBBF24.toInt(), 0xFFA78BFA.toInt(), 0xFFF87171.toInt(),
)

private fun axisNumber(v: Float): String =
    if (v == v.toLong().toFloat()) v.toLong().toString() else String.format(Locale.US, "%.1f", v)

/**
 * Chart bitmap (Glance has no chart). Types bar / line / area / point / pie (donut with
 * `innerRadius`); `series` groups points into several lines or grouped bars; `yMin`/`yMax`
 * fix the scale; `interpolation` linear / monotone / step; axes and legend are drawn
 * inside the same bitmap. x labels on v2 charts unless `showXAxis: false` (legacy: only `true`).
 */
/** Any v2 chart option (as `usesSwiftCharts` in RenderData.swift / `greedy` in layout.ts). */
fun isV2Chart(el: JSONObject): Boolean {
    if (el.optString("chartType") == "point") return true
    if (listOf("showXAxis", "showYAxis", "showLegend", "yMin", "yMax", "interpolation", "innerRadius").any { el.has(it) && !el.isNull(it) }) return true
    val data = el.optJSONArray("chartData") ?: return false
    return (0 until data.length()).any { data.optJSONObject(it)?.let { p -> p.has("series") && !p.isNull("series") } == true }
}

fun drawChartBitmap(context: Context, ink: Ink, el: JSONObject, slotWDp: Float = 0f, slotHDp: Float = 0f): Bitmap? {
    val data = el.optJSONArray("chartData") ?: return null
    if (data.length() == 0) return null

    val tint = ink.color(el.opt("tint"))
    val points = mutableListOf<ChartPt>()
    for (i in 0 until data.length()) {
        val p = data.optJSONObject(i) ?: continue
        val value = p.optDouble("value", 0.0).toFloat()
        val pointColor = ink.color(p.opt("color"))
        val fallback = pointColor ?: tint ?: 0xFF4FC3F7.toInt()
        points += ChartPt(value, fallback, pointColor, p.widgetString("label", ""), p.widgetString("series", ""))
    }
    if (points.isEmpty()) return null

    val chartType = el.widgetString("chartType", "bar").lowercase(Locale.US)
    val frame = el.optJSONObject("frame")
    val widthDp = if (chartType == "pie") {
        frame?.optDouble("width", 80.0)?.toFloat() ?: 80f
    } else if (slotWDp > 0f) {
        slotWDp
    } else {
        frame?.optDouble("width", 180.0)?.toFloat() ?: 180f
    }
    val heightDp = if (chartType == "pie") {
        widthDp
    } else if (slotHDp > 0f) {
        slotHDp
    } else {
        frame?.optDouble("height", 84.0)?.toFloat() ?: 84f
    }
    val w = dpToPx(context, widthDp).coerceAtLeast(if (chartType == "pie") 64 else 80)
    val h = dpToPx(context, heightDp).coerceAtLeast(if (chartType == "pie") 64 else 44)
    val bmp = Bitmap.createBitmap(w, h, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bmp)

    val bgArgb = ink.background(el.opt("background"))
    if (bgArgb != null) {
        canvas.drawColor(bgArgb)
    }

    // Series in order of first appearance; a point without `series` belongs to "".
    val seriesMap = LinkedHashMap<String, MutableList<ChartPt>>()
    for (p in points) seriesMap.getOrPut(p.series) { mutableListOf() } += p
    val series = seriesMap.entries.toList()
    val multi = series.size > 1
    val seriesColors = series.mapIndexed { i, (_, pts) ->
        pts.firstNotNullOfOrNull { it.explicit }
            ?: if (i == 0) tint ?: CHART_PALETTE[0] else CHART_PALETTE[i % CHART_PALETTE.size]
    }

    val isPie = chartType == "pie"
    // x labels: Swift Charts / desktop show them on v2 charts unless `showXAxis: false`;
    // legacy charts only with `showXAxis: true`.
    val showX = !isPie && el.optBoolean("showXAxis", isV2Chart(el))
    val showY = !isPie && el.optBoolean("showYAxis", false)
    val legend: List<Pair<String, Int>> = when {
        !el.optBoolean("showLegend", false) -> emptyList()
        isPie -> points.map { it.label to it.color }.filter { it.first.isNotBlank() }
        else -> series.mapIndexed { i, (name, _) -> name to seriesColors[i] }.filter { it.first.isNotBlank() }
    }
    val axisInk = if (ink.dark) 0xFFC7C7CC.toInt() else 0xFF555555.toInt()
    val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = axisInk; textSize = dpToPx(context, 9f).toFloat() }

    val yMinOpt = if (el.has("yMin") && !el.isNull("yMin")) el.optDouble("yMin").toFloat() else null
    val yMaxOpt = if (el.has("yMax") && !el.isNull("yMax")) el.optDouble("yMax").toFloat() else null
    val dataMax = points.maxOf { it.value }
    val dataMin = points.minOf { it.value }
    // Every chart type: from 0 (or the data minimum when below it) unless `yMin` / `yMax` fix
    // the scale, as desktop and Swift Charts.
    val lo = yMinOpt ?: minOf(0f, dataMin)
    // Never below `lo` (a `yMin` over the data or over `yMax`): `coerceIn(lo, hi)` throws on an empty range.
    val hi = (yMaxOpt ?: dataMax.coerceAtLeast(0.0001f)).coerceAtLeast(lo)
    val span = (hi - lo).takeIf { it > 0.0001f } ?: 1f

    val pad = dpToPx(context, 6f).toFloat()
    val textH = textPaint.textSize * 1.4f
    val legendH = if (legend.isNotEmpty()) textH else 0f
    val xAxisH = if (showX) textH else 0f
    val yGutter = if (showY) maxOf(textPaint.measureText(axisNumber(hi)), textPaint.measureText(axisNumber(lo))) + dpToPx(context, 4f) else 0f
    val chartRect = RectF(pad + yGutter, pad, w - pad, h - pad - xAxisH - legendH)
    if (isPie && legendH > 0f) {
        // Keep the pie round above the legend row.
        val side = minOf(chartRect.width(), chartRect.height())
        chartRect.set(chartRect.centerX() - side / 2, chartRect.top, chartRect.centerX() + side / 2, chartRect.top + side)
    }
    fun yOf(v: Float) = chartRect.bottom - ((v.coerceIn(lo, hi) - lo) / span) * chartRect.height()
    val maxLen = series.maxOf { it.value.size }
    fun xOf(i: Int) = chartRect.left + chartRect.width() * (i.toFloat() / (maxLen - 1).coerceAtLeast(1))

    when (chartType) {
        "line", "area", "point" -> {
            val interpolation = el.widgetString("interpolation", "")
            series.forEachIndexed { si, (_, pts) ->
                val color = if (multi) seriesColors[si] else pts.first().color
                val xs = FloatArray(pts.size) { xOf(it) }
                val ys = FloatArray(pts.size) { yOf(pts[it].value) }
                if (chartType != "point" && pts.size > 1) {
                    val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                        style = Paint.Style.STROKE
                        this.color = color
                        strokeWidth = dpToPx(context, 2.5f).toFloat()
                        strokeJoin = Paint.Join.ROUND
                        strokeCap = Paint.Cap.ROUND
                    }
                    val path = Path()
                    val area = Path()
                    path.moveTo(xs[0], ys[0])
                    area.moveTo(xs[0], chartRect.bottom)
                    area.lineTo(xs[0], ys[0])
                    for (i in 0 until pts.size - 1) {
                        val x1 = xs[i]; val y1 = ys[i]; val x2 = xs[i + 1]; val y2 = ys[i + 1]
                        when {
                            interpolation == "step" -> {
                                path.lineTo(x2, y1); path.lineTo(x2, y2)
                                area.lineTo(x2, y1); area.lineTo(x2, y2)
                            }
                            interpolation == "linear" || pts.size == 2 -> {
                                path.lineTo(x2, y2); area.lineTo(x2, y2)
                            }
                            else -> {
                                // Horizontal tangents at each point: smooth, never overshoots (monotone).
                                val cx1 = x1 + (x2 - x1) / 3f
                                val cx2 = x1 + 2f * (x2 - x1) / 3f
                                path.cubicTo(cx1, y1, cx2, y2, x2, y2)
                                area.cubicTo(cx1, y1, cx2, y2, x2, y2)
                            }
                        }
                    }
                    if (chartType == "area") {
                        area.lineTo(xs.last(), chartRect.bottom)
                        area.close()
                        canvas.drawPath(area, Paint(Paint.ANTI_ALIAS_FLAG).apply {
                            style = Paint.Style.FILL
                            this.color = (color and 0x55FFFFFF)
                        })
                    }
                    canvas.drawPath(path, stroke)
                }
                // Point markers (the whole chart for `point`).
                val dot = Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL }
                val r = dpToPx(context, if (chartType == "point") 3.5f else 2.5f).toFloat()
                for (i in pts.indices) {
                    dot.color = if (multi) color else pts[i].color
                    canvas.drawCircle(xs[i], ys[i], r, dot)
                }
            }
        }
        "pie" -> {
            val total = points.sumOf { it.value.toDouble() }.toFloat().coerceAtLeast(0.0001f)
            var start = -90f
            for (p in points) {
                val sweep = (p.value / total) * 360f
                val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.FILL
                    this.color = p.color
                }
                canvas.drawArc(chartRect, start, sweep, true, paint)
                start += sweep
            }
            val inner = el.optDouble("innerRadius", 0.0).toFloat().coerceIn(0f, 0.95f)
            if (inner > 0f) {
                canvas.drawCircle(
                    chartRect.centerX(), chartRect.centerY(), chartRect.width() / 2f * inner,
                    Paint(Paint.ANTI_ALIAS_FLAG).apply { xfermode = android.graphics.PorterDuffXfermode(android.graphics.PorterDuff.Mode.CLEAR) },
                )
                bgArgb?.let {
                    // Re-fill the hole with the chart background so it is not see-through.
                    canvas.drawCircle(
                        chartRect.centerX(), chartRect.centerY(), chartRect.width() / 2f * inner,
                        Paint(Paint.ANTI_ALIAS_FLAG).apply { color = it },
                    )
                }
            }
        }
        else -> {
            // Scale from 0 (or min(0, dataMin)) so the smallest positive bar isn't zero-height.
            val gap = dpToPx(context, 3f).toFloat()
            val groupW = ((chartRect.width() - gap * (maxLen - 1)) / maxLen).coerceAtLeast(1f)
            val inner = if (multi) dpToPx(context, 1f).toFloat() else 0f
            val barW = ((groupW - inner * (series.size - 1)) / series.size).coerceAtLeast(1f)
            series.forEachIndexed { si, (_, pts) ->
                for (i in pts.indices) {
                    val x = chartRect.left + i * (groupW + gap) + si * (barW + inner)
                    val y = yOf(pts[i].value)
                    val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                        style = Paint.Style.FILL
                        color = if (multi) seriesColors[si] else pts[i].color
                    }
                    canvas.drawRoundRect(RectF(x, y, x + barW, chartRect.bottom), barW / 4f, barW / 4f, paint)
                }
            }
        }
    }

    if (showY) {
        textPaint.textAlign = Paint.Align.RIGHT
        val x = chartRect.left - dpToPx(context, 3f)
        canvas.drawText(axisNumber(hi), x, chartRect.top - textPaint.ascent(), textPaint)
        canvas.drawText(axisNumber(lo), x, chartRect.bottom, textPaint)
        canvas.drawLine(chartRect.left, chartRect.top, chartRect.left, chartRect.bottom, Paint(textPaint).apply { alpha = 0x60 })
    }
    if (showX) {
        textPaint.textAlign = Paint.Align.CENTER
        val labels = series.maxByOrNull { it.value.size }!!.value
        val y = chartRect.bottom + textH - textPaint.descent()
        val gap = dpToPx(context, 3f).toFloat()
        val groupW = (chartRect.width() - gap * (maxLen - 1)) / maxLen
        labels.forEachIndexed { i, p ->
            val x = if (chartType == "bar" || chartType !in setOf("line", "area", "point")) {
                chartRect.left + i * (groupW + gap) + groupW / 2f
            } else xOf(i)
            canvas.drawText(p.label, x.coerceIn(textPaint.textSize, w - textPaint.textSize), y, textPaint)
        }
    }
    if (legend.isNotEmpty()) {
        textPaint.textAlign = Paint.Align.LEFT
        val y = h - pad - textPaint.descent()
        val r = textPaint.textSize / 3f
        var x = pad + yGutter
        val dot = Paint(Paint.ANTI_ALIAS_FLAG)
        for ((name, color) in legend) {
            if (x > w - pad) break
            dot.color = color
            canvas.drawCircle(x + r, y - textPaint.textSize / 3f, r, dot)
            x += r * 2 + dpToPx(context, 3f)
            canvas.drawText(name, x, y, textPaint)
            x += textPaint.measureText(name) + dpToPx(context, 8f)
        }
    }
    return bmp
}

fun drawCanvasBitmap(context: Context, ink: Ink, el: JSONObject): Bitmap? {
    val commands = el.optJSONArray("elements") ?: return null
    if (commands.length() == 0) return null
    val density = context.resources.displayMetrics.density
    fun sx(v: Double): Float = (v * density).toFloat()
    val width = dpToPx(context, el.optDouble("width", 180.0).toFloat()).coerceAtLeast(40)
    val height = dpToPx(context, el.optDouble("height", 100.0).toFloat()).coerceAtLeast(30)
    val bmp = Bitmap.createBitmap(width, height, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bmp)

    val bg = ink.background(el.opt("background"))
    if (bg != null) canvas.drawColor(bg)

    for (i in 0 until commands.length()) {
        val cmd = commands.optJSONObject(i) ?: continue
        val draw = cmd.widgetString("draw", "")
        when (draw) {
            "circle" -> {
                val cx = sx(cmd.optDouble("cx", 0.0))
                val cy = sx(cmd.optDouble("cy", 0.0))
                val r = sx(cmd.optDouble("r", 0.0))
                val fill = paintFill(ink, cmd.opt("fill"), "#000000")
                canvas.drawCircle(cx, cy, r, fill)
                val strokeRaw = cmd.opt("stroke")
                if (strokeRaw != null) {
                    val stroke = paintStroke(
                        ink,
                        strokeRaw,
                        sx(cmd.optDouble("strokeWidth", 1.0)),
                        "#000000"
                    )
                    if (stroke != null) canvas.drawCircle(cx, cy, r, stroke)
                }
            }
            "line" -> {
                val p = paintStroke(
                    ink,
                    cmd.opt("stroke"),
                    sx(cmd.optDouble("strokeWidth", 1.0)),
                    "#000000"
                )
                if (p == null) continue
                canvas.drawLine(
                    sx(cmd.optDouble("x1", 0.0)),
                    sx(cmd.optDouble("y1", 0.0)),
                    sx(cmd.optDouble("x2", 0.0)),
                    sx(cmd.optDouble("y2", 0.0)),
                    p
                )
            }
            "rect" -> {
                val x = sx(cmd.optDouble("x", 0.0))
                val y = sx(cmd.optDouble("y", 0.0))
                val w = sx(cmd.optDouble("width", 0.0))
                val h = sx(cmd.optDouble("height", 0.0))
                val rr = sx(cmd.optDouble("cornerRadius", 0.0))
                val rect = RectF(x, y, x + w, y + h)
                val fill = paintFill(ink, cmd.opt("fill"), "#000000")
                canvas.drawRoundRect(rect, rr, rr, fill)
                val strokeRaw = cmd.opt("stroke")
                if (strokeRaw != null) {
                    val stroke = paintStroke(
                        ink,
                        strokeRaw,
                        sx(cmd.optDouble("strokeWidth", 1.0)),
                        "#000000"
                    )
                    if (stroke != null) canvas.drawRoundRect(rect, rr, rr, stroke)
                }
            }
            "arc" -> {
                val cx = sx(cmd.optDouble("cx", 0.0))
                val cy = sx(cmd.optDouble("cy", 0.0))
                val r = sx(cmd.optDouble("r", 0.0))
                val start = cmd.optDouble("startAngle", 0.0).toFloat()
                val end = cmd.optDouble("endAngle", 0.0).toFloat()
                val rect = RectF(cx - r, cy - r, cx + r, cy + r)
                val strokeW = sx(cmd.optDouble("strokeWidth", 1.0))
                val stroke = paintStroke(ink, cmd.opt("stroke"), strokeW, null)
                val fallbackStroke = if (stroke == null) {
                    paintStroke(ink, cmd.opt("fill"), strokeW, "#000000")
                } else stroke
                if (fallbackStroke == null) continue
                canvas.drawArc(rect, start, end - start, false, fallbackStroke)
            }
            "text" -> {
                val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
                    style = Paint.Style.FILL
                    color = ink.color(cmd.opt("color")) ?: android.graphics.Color.BLACK
                    textSize = sx(cmd.optDouble("fontSize", 12.0))
                }
                canvas.drawText(
                    cmd.widgetString("content", ""),
                    sx(cmd.optDouble("x", 0.0)),
                    sx(cmd.optDouble("y", 0.0)),
                    paint
                )
            }
            "path" -> {
                val d = cmd.widgetString("d", "")
                val path = try {
                    androidx.compose.ui.graphics.vector.PathParser().parsePathString(d).toPath().asAndroidPath()
                } catch (_: RuntimeException) {
                    continue
                }
                path.transform(Matrix().apply { setScale(density, density) })
                val fillRaw = cmd.opt("fill")
                if (fillRaw != null && fillRaw.toString().isNotBlank() && fillRaw.toString() != "none") {
                    canvas.drawPath(path, paintFill(ink, fillRaw, "#000000"))
                }
                val strokeRaw = cmd.opt("stroke")
                if (strokeRaw != null) {
                    val stroke = paintStroke(
                        ink,
                        strokeRaw,
                        sx(cmd.optDouble("strokeWidth", 1.0)),
                        "#000000"
                    )
                    if (stroke != null) canvas.drawPath(path, stroke)
                }
            }
        }
    }
    return bmp
}

fun drawProgressBitmap(context: Context, ink: Ink, el: JSONObject, percent: Int): Bitmap? {
    val barStyle = el.widgetString("barStyle", "linear").lowercase(Locale.US)
    val (tint, bgColor) = barColors(ink, el)
    val thickness = el.optDouble("thickness", -1.0).toFloat()
    if (barStyle == "circular") {
        val sizeDp = el.optJSONObject("frame")?.optDouble("width", 40.0)?.toFloat() ?: 40f
        val s = dpToPx(context, sizeDp).coerceAtLeast(32)
        val bmp = Bitmap.createBitmap(s, s, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bmp)
        val stroke = if (thickness > 0f) dpToPx(context, thickness).toFloat().coerceAtMost(s / 2f) else (s * 0.12f).coerceAtLeast(3f)
        val pad = stroke / 2f + 1f
        val rect = RectF(pad, pad, s - pad, s - pad)
        val track = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = stroke
            color = bgColor
            strokeCap = Paint.Cap.ROUND
        }
        val prog = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            strokeWidth = stroke
            color = tint
            strokeCap = Paint.Cap.ROUND
        }
        canvas.drawArc(rect, -90f, 360f, false, track)
        canvas.drawArc(rect, -90f, 360f * (percent.coerceIn(0, 100) / 100f), false, prog)
        return bmp
    }

    return drawBarBitmap(tint, bgColor, percent, dpToPx(context, 180f), dpToPx(context, if (thickness > 0f) thickness else 6f))
}

/** Linear capsule bar (track + fill) at `w`×`h` px; the caller draws it at its real width. */
fun drawBarBitmap(tint: Int, track: Int, percent: Int, w: Int, h: Int): Bitmap {
    val bmp = Bitmap.createBitmap(w.coerceAtLeast(1), h.coerceAtLeast(1), Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bmp)
    val radius = bmp.height / 2f
    val filledW = bmp.width * (percent.coerceIn(0, 100) / 100f)
    canvas.drawRoundRect(RectF(0f, 0f, bmp.width.toFloat(), bmp.height.toFloat()), radius, radius,
        Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; color = track })
    if (filledW > 0f) {
        // At least a dot, like Apple's `max(width * frac, 2)`.
        canvas.drawRoundRect(RectF(0f, 0f, filledW.coerceAtLeast(bmp.height.toFloat()), bmp.height.toFloat()), radius, radius,
            Paint(Paint.ANTI_ALIAS_FLAG).apply { style = Paint.Style.FILL; color = tint })
    }
    return bmp
}

/** Tint and track ARGB of a progress / gauge bar (`trackColor` or 25 % of the tint). */
fun barColors(ink: Ink, el: JSONObject): Pair<Int, Int> {
    val tint = ink.color(el.opt("tint")) ?: 0xFF4FC3F7.toInt()
    val track = ink.color(el.opt("trackColor")) ?: trackColorFromTint(tint, ink.dark)
    return tint to track
}

/** Circular gauge ring (dp) when no frame width; Apple draws 56 pt. */
const val GAUGE_RING_DP = 56

/**
 * Ring side (dp) of a circular gauge: its frame's width (a zero / negative one falls back to
 * the ring, as Swift), else [GAUGE_RING_DP] or the slot's room when less, the picture being
 * [heightRatio] rings high (label, end labels). A 0 slot side is unknown. As Swift's
 * `gaugeRing`: a 50 pt watch circular got a 56 pt ring outside its mask.
 */
fun gaugeRingDp(frame: JSONObject?, slotW: Float, slotH: Float, heightRatio: Float): Int {
    if (frame != null) return frame.optDouble("width", GAUGE_RING_DP.toDouble()).toInt().takeIf { it > 0 } ?: GAUGE_RING_DP
    var side = GAUGE_RING_DP.toFloat()
    if (slotW > 0f) side = minOf(side, slotW)
    if (slotH > 0f) side = minOf(side, slotH / heightRatio)
    return side.toInt().coerceAtLeast(1)
}

/** Ring + label height over ring size (caption2 + a 4 pt gap, minus Android font padding ≈ 0.28 of 56 pt). */
const val GAUGE_LABEL_RATIO = 1.28f

fun drawGaugeBitmap(context: Context, ink: Ink, el: JSONObject, percent: Int): Bitmap? {
    val tint = ink.color(el.opt("tint")) ?: 0xFF4FC3F7.toInt()
    val dark = ink.dark
    val labelInk = ink.color(el.opt("color")) ?: if (dark) 0xFFF2F2F7.toInt() else 0xFF111111.toInt()
    val label = el.widgetString("label", "")
    val valueLabel = when {
        el.has("currentValueLabel") -> el.widgetString("currentValueLabel", "")
        el.has("value") -> "$percent%"
        else -> ""
    }

    val minLabel = el.widgetString("minLabel", "")
    val maxLabel = el.widgetString("maxLabel", "")
    val hasEnds = minLabel.isNotBlank() || maxLabel.isNotBlank()
    val frame = el.optJSONObject("frame")
    // Apple: 56 pt ring, 5 pt stroke, caption value, caption2 label 4 pt below.
    val sizeDp = frame?.optDouble("width", GAUGE_RING_DP.toDouble())?.toFloat() ?: GAUGE_RING_DP.toFloat()
    val ring = dpToPx(context, sizeDp).coerceAtLeast(48)
    val labelH = if (label.isNotBlank()) (ring * (GAUGE_LABEL_RATIO - 1f)).toInt().coerceAtLeast(12) else 0
    val endsH = if (hasEnds) (ring * 0.18f).toInt().coerceAtLeast(10) else 0
    val s = ring
    val totalH = ring + labelH + endsH
    val bmp = Bitmap.createBitmap(s, totalH, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bmp)
    val stroke = (ring * 0.09f).coerceAtLeast(4f)
    val pad = stroke / 2f + 1f
    val rect = RectF(pad, pad, s - pad, ring - pad)

    val track = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = stroke
        color = trackColorFromTint(tint, dark)
        strokeCap = Paint.Cap.ROUND
    }
    val prog = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        strokeWidth = stroke
        color = tint
        strokeCap = Paint.Cap.ROUND
    }
    canvas.drawArc(rect, -90f, 360f, false, track)
    canvas.drawArc(rect, -90f, 360f * (percent.coerceIn(0, 100) / 100f), false, prog)

    val valuePaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = labelInk
        textAlign = Paint.Align.CENTER
        textSize = ring * 0.22f
        typeface = Typeface.DEFAULT_BOLD
    }
    val cx = s / 2f
    val cy = ring / 2f - (valuePaint.descent() + valuePaint.ascent()) / 2f
    canvas.drawText(valueLabel, cx, cy, valuePaint)

    if (label.isNotBlank()) {
        val labelPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = labelInk
            textAlign = Paint.Align.CENTER
            textSize = ring * 0.2f
            typeface = Typeface.DEFAULT
        }
        val ly = ring + labelH / 2f - (labelPaint.descent() + labelPaint.ascent()) / 2f
        canvas.drawText(label, cx, ly, labelPaint)
    }
    if (hasEnds) drawEndLabels(canvas, minLabel, maxLabel, 0f, s.toFloat(), totalH.toFloat(), endsH * 0.85f, labelInk)
    return bmp
}

/** Gauge `minLabel` / `maxLabel`: small text at the bottom-left / bottom-right. */
private fun drawEndLabels(canvas: Canvas, min: String, max: String, left: Float, right: Float, bottom: Float, size: Float, ink: Int) {
    val p = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = ink; textSize = size; alpha = 0xB0 }
    val y = bottom - p.descent()
    if (min.isNotBlank()) { p.textAlign = Paint.Align.LEFT; canvas.drawText(min, left, y, p) }
    if (max.isNotBlank()) { p.textAlign = Paint.Align.RIGHT; canvas.drawText(max, right, y, p) }
}

fun paintFill(ink: Ink, color: Any?, fallbackHex: String): Paint {
    return Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        this.color = ink.color(color) ?: Colors.argb(fallbackHex, ink.dark) ?: android.graphics.Color.BLACK
    }
}

fun paintStroke(ink: Ink, color: Any?, width: Float, fallbackHex: String?): Paint? {
    if (color == null && fallbackHex == null) return null
    return Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.STROKE
        val fallback = fallbackHex?.let { Colors.argb(it, ink.dark) } ?: android.graphics.Color.BLACK
        this.color = ink.color(color) ?: fallback
        strokeWidth = width.coerceAtLeast(1f)
    }
}

/** [frameW]/[frameH] (dp): draw at the frame's aspect so corners and ellipses are not stretched. */
fun drawShapeBitmap(context: Context, ink: Ink, el: JSONObject, sizeDp: Int, frameW: Float = -1f, frameH: Float = -1f): Bitmap? {
    val shape = el.widgetString("shapeType", "circle").lowercase(Locale.US)
    val framed = frameW > 0f && frameH > 0f
    val heightPx = dpToPx(context, if (framed) frameH else sizeDp.toFloat()).coerceAtLeast(8)
    // Capsule: width = 2*size, height = size
    val widthPx = when {
        framed -> dpToPx(context, frameW).coerceAtLeast(8)
        shape == "capsule" -> dpToPx(context, (sizeDp * 2).toFloat()).coerceAtLeast(8)
        else -> heightPx
    }
    val bmp = Bitmap.createBitmap(widthPx, heightPx, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(bmp)
    val rect = RectF(0f, 0f, widthPx.toFloat(), heightPx.toFloat())
    val fillColor = ink.color(el.opt("fill")) ?: 0xFF888888.toInt()
    val strokeArgb = ink.color(el.opt("stroke"))
    val density = context.resources.displayMetrics.density
    // strokeWidth / cornerRadius are points (dp), like every other IR length.
    val strokeW = el.optDouble("strokeWidth", 0.0).toFloat().coerceAtLeast(0f) * density

    val fill = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        style = Paint.Style.FILL
        color = fillColor
    }
    val capsuleRadius = minOf(widthPx, heightPx) / 2f
    val roundedR = el.optDouble("cornerRadius", 0.0).toFloat().coerceAtLeast(0f) * density
    when (shape) {
        "capsule" -> canvas.drawRoundRect(rect, capsuleRadius, capsuleRadius, fill)
        "rectangle", "roundedrectangle" -> canvas.drawRoundRect(rect, roundedR, roundedR, fill)
        else -> canvas.drawOval(rect, fill) // circle, ellipse
    }

    if (strokeArgb != null && strokeW > 0f) {
        val stroke = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            style = Paint.Style.STROKE
            color = strokeArgb
            strokeWidth = strokeW
        }
        val inset = strokeW / 2f
        val sr = RectF(inset, inset, widthPx - inset, heightPx - inset)
        when (shape) {
            "capsule" -> canvas.drawRoundRect(sr, capsuleRadius, capsuleRadius, stroke)
            "rectangle", "roundedrectangle" -> canvas.drawRoundRect(sr, roundedR, roundedR, stroke)
            else -> canvas.drawOval(sr, stroke)
        }
    }
    return bmp
}
