package git.s00d.widgets

import android.annotation.SuppressLint
import android.content.Context
import android.net.Uri
import android.util.Log
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.unit.sp
import androidx.glance.layout.Alignment
import androidx.glance.layout.ContentScale
import androidx.glance.text.FontStyle
import androidx.glance.text.FontWeight
import androidx.glance.text.TextAlign
import androidx.glance.text.TextDecoration
import androidx.glance.text.TextStyle
import androidx.glance.unit.ColorProvider
import org.json.JSONObject
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale
import java.util.TimeZone

/** Per-render luminance override — ThreadLocal so concurrent Glance paints don't cross-contaminate. */
internal val WIDGET_SURFACE_DARK = ThreadLocal<Boolean?>()

internal fun resolveBackgroundProvider(context: Context, value: Any?): ColorProvider? {
    if (value == null) return null
    if (value is String) return colorProviderFromString(context, value)
    if (value !is JSONObject) return null

    if (value.has("light") || value.has("dark")) return adaptiveColorProvider(context, value)
    if (value.has("colors") || value.has("stops")) {
        val first = value.optJSONArray("stops")?.optJSONObject(0)?.widgetString("color", "")
            ?: value.optJSONArray("colors")?.optString(0, "")
        if (!first.isNullOrEmpty()) {
            // Glance has no gradient brush here — degrade to first stop explicitly.
            Log.d("TauriGlanceWidget", "background gradient degraded to first color stop (Glance limitation)")
            return colorProviderFromString(context, first)
        }
    }
    return null
}

internal fun resolveColorProvider(context: Context, value: Any?): ColorProvider? {
    if (value == null) return null
    if (value is String) return colorProviderFromString(context, value)
    if (value is JSONObject) {
        if (value.has("light") || value.has("dark")) return adaptiveColorProvider(context, value)
    }
    return null
}

/**
 * `{light, dark}`: a day / night provider the launcher resolves with its own night mode when
 * nothing pins the surface ([WIDGET_SURFACE_DARK] unset); otherwise the side that contrasts
 * with the widget's explicit background.
 */
internal fun adaptiveColorProvider(context: Context, value: JSONObject): ColorProvider? {
    val light = value.widgetString("light", value.widgetString("dark", ""))
    val dark = value.widgetString("dark", light)
    WIDGET_SURFACE_DARK.get()?.let { pinned -> return colorProviderFromString(context, if (pinned) dark else light) }
    val day = parseColor(context, light) ?: return null
    // An invalid side makes the whole pair unset, as on Apple and the desktop.
    val night = parseColor(context, dark) ?: return null
    return androidx.glance.color.ColorProvider(day = day, night = night)
}

/** Semantic IR color → library color resource (day / night, dynamic accent on 12+). */
internal fun semanticColorRes(raw: String): Int? = when (raw.lowercase(Locale.US)) {
    "label" -> R.color.tauri_color_label
    "secondarylabel" -> R.color.tauri_color_secondarylabel
    "separator" -> R.color.tauri_color_separator
    "systembackground" -> R.color.tauri_color_systembackground
    "secondarysystembackground" -> R.color.tauri_color_secondarysystembackground
    "accent" -> R.color.tauri_color_accent
    "tertiarylabel" -> R.color.tauri_color_tertiarylabel
    "systemred" -> R.color.tauri_color_systemred
    "systemgreen" -> R.color.tauri_color_systemgreen
    "systemblue" -> R.color.tauri_color_systemblue
    "systemorange" -> R.color.tauri_color_systemorange
    "systemyellow" -> R.color.tauri_color_systemyellow
    "systempurple" -> R.color.tauri_color_systempurple
    "systempink" -> R.color.tauri_color_systempink
    "systemgray" -> R.color.tauri_color_systemgray
    else -> null
}

// RestrictedApi: Glance has no public resource ColorProvider; a fixed day/night pair would
// drop the @android:color/system_* (wallpaper) values in values-v31.
@SuppressLint("RestrictedApi")
internal fun colorProviderFromString(context: Context, raw: String): ColorProvider? {
    // No explicit widget background: semantic colors follow the launcher (night, wallpaper).
    if (WIDGET_SURFACE_DARK.get() == null) colorSpec(raw)?.let(::semanticColorRes)?.let { return ColorProvider(it) }
    val c = parseColor(context, raw) ?: return null
    return ColorProvider(c)
}

/** Semantic names of the color grammar (exact spelling). */
private val SEMANTIC_COLOR_NAMES = setOf(
    "label", "secondaryLabel", "tertiaryLabel", "systemBackground", "secondarySystemBackground",
    "accent", "separator", "systemRed", "systemGreen", "systemBlue", "systemOrange", "systemYellow",
    "systemPurple", "systemPink", "systemGray",
)
private val HEX_COLOR = Regex("#([0-9a-fA-F]{3,4}|[0-9a-fA-F]{6}|[0-9a-fA-F]{8})")

/**
 * The one color grammar of `ColorValue` strings (ADR 0001; `tests/fixtures/decode/colors.json`,
 * same on Apple and the desktop): `#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA` (alpha last), the
 * documented named colors, `transparent`. Canonical `#rrggbbaa` or the name; null when invalid (the
 * field is unset and the element's default applies).
 */
internal fun colorSpec(raw: String): String? {
    if (raw in SEMANTIC_COLOR_NAMES) return raw
    if (raw == "transparent") return "#00000000"
    val h = HEX_COLOR.matchEntire(raw)?.groupValues?.get(1)?.lowercase(Locale.US) ?: return null
    val full = if (h.length <= 4) h.map { "$it$it" }.joinToString("") else h
    return "#" + if (full.length == 6) full + "ff" else full
}

internal fun parseColor(context: Context, raw: String): Color? {
    val spec = colorSpec(raw) ?: return null
    if (!spec.startsWith("#")) return semanticColor(context, spec)
    val v = spec.substring(1).toLong(16)
    return Color(red = (v shr 24 and 0xFF).toInt(), green = (v shr 16 and 0xFF).toInt(), blue = (v shr 8 and 0xFF).toInt(), alpha = (v and 0xFF).toInt())
}

internal fun semanticColor(context: Context, raw: String): Color? {
    val dark = surfaceIsDark(context)
    return when (raw.lowercase(Locale.US)) {
        "label" -> if (dark) Color(0xFFF2F2F7) else Color(0xFF111111)
        "secondarylabel" -> if (dark) Color(0xFFC7C7CC) else Color(0xFF555555)
        "separator" -> if (dark) Color(0xFF3A3A3C) else Color(0xFFD1D1D6)
        "systembackground" -> if (dark) Color(0xFF1C1C1E) else Color(0xFFFFFFFF)
        "secondarysystembackground" -> if (dark) Color(0xFF2C2C2E) else Color(0xFFF2F2F7)
        "accent" -> if (dark) Color(0xFF89B4FA) else Color(0xFF2563EB)
        "tertiarylabel" -> if (dark) Color(0xFF464649) else Color(0xFFC4C4C7)
        "systemred" -> if (dark) Color(0xFFFF453A) else Color(0xFFFF3B30)
        "systemgreen" -> if (dark) Color(0xFF30D158) else Color(0xFF34C759)
        "systemblue" -> if (dark) Color(0xFF0A84FF) else Color(0xFF007AFF)
        "systemorange" -> if (dark) Color(0xFFFF9F0A) else Color(0xFFFF9500)
        "systemyellow" -> if (dark) Color(0xFFFFD60A) else Color(0xFFFFCC00)
        "systempurple" -> if (dark) Color(0xFFBF5AF2) else Color(0xFFAF52DE)
        "systempink" -> if (dark) Color(0xFFFF375F) else Color(0xFFFF2D55)
        "systemgray" -> if (dark) Color(0xFF8E8E93) else Color(0xFF8E8E93)
        else -> null
    }
}

internal fun isDarkMode(context: Context): Boolean {
    val mode = context.resources.configuration.uiMode and android.content.res.Configuration.UI_MODE_NIGHT_MASK
    return mode == android.content.res.Configuration.UI_MODE_NIGHT_YES
}

/** Prefer widget background luminance; fall back to system night mode. */
internal fun surfaceIsDark(context: Context): Boolean {
    return WIDGET_SURFACE_DARK.get() ?: isDarkMode(context)
}

internal fun inferSurfaceDark(context: Context, background: Any?): Boolean? {
    if (background == null || background === JSONObject.NULL) return null
    when (background) {
        is String -> {
            val s = background.trim()
            if (s.equals("null", true) || s.equals("undefined", true) || s.isEmpty()) return null
            if (s.equals("systemBackground", true) || s.equals("adaptive", true)) return null
            val c = parseColor(context, s) ?: return null
            return luminanceOf(c) < 0.45f
        }
        is JSONObject -> {
            // adaptive: { light, dark } — use light for harness luminance; production follows system
            val hex = background.widgetString("light", background.widgetString("dark", ""))
            if (hex.isBlank()) return null
            val c = parseColor(context, hex) ?: return null
            return luminanceOf(c) < 0.45f
        }
        else -> return null
    }
}

internal fun luminanceOf(color: Color): Float {
    val r = color.red
    val g = color.green
    val b = color.blue
    return 0.2126f * r + 0.7152f * g + 0.0722f * b
}

/** Track color ≈ tint @ 25% alpha over transparent (matches desktop tintTrack). */
internal fun trackColorFromTint(tintArgb: Int, surfaceDark: Boolean): Int {
    val a = 0x40 // ~25%
    val r = android.graphics.Color.red(tintArgb)
    val g = android.graphics.Color.green(tintArgb)
    val b = android.graphics.Color.blue(tintArgb)
    if (a > 0) {
        // Composite onto dark/light surface for opaque bitmap pixels
        val sr = if (surfaceDark) 0x0d else 0xe5
        val sg = if (surfaceDark) 0x11 else 0xe7
        val sb = if (surfaceDark) 0x17 else 0xeb
        val af = a / 255f
        val cr = (r * af + sr * (1 - af)).toInt().coerceIn(0, 255)
        val cg = (g * af + sg * (1 - af)).toInt().coerceIn(0, 255)
        val cb = (b * af + sb * (1 - af)).toInt().coerceIn(0, 255)
        return android.graphics.Color.rgb(cr, cg, cb)
    }
    return android.graphics.Color.rgb(r, g, b)
}

internal fun textStyleFromElement(context: Context, el: JSONObject): TextStyle {
    val color = resolveColorProvider(context, el.opt("color")) ?: semanticLabelProvider(context)
    val semantic = semanticTextSizeSp(el.widgetString("textStyle", ""))
    val explicit = el.optDouble("fontSize", -1.0)
    // textStyle overrides fontSize when both are set (models.rs contract)
    val size = when {
        semantic > 0f -> semantic.toDouble()
        explicit > 0 -> explicit
        else -> -1.0
    }
    val weight = when (el.widgetString("fontWeight", "").lowercase(Locale.US)) {
        "bold", "heavy", "black", "semibold", "600", "700", "800", "900" -> FontWeight.Bold
        "medium", "500" -> FontWeight.Medium
        else -> FontWeight.Normal
    }
    val align = when (el.widgetString("alignment", "").lowercase(Locale.US)) {
        "center", "middle" -> TextAlign.Center
        "trailing", "right", "end" -> TextAlign.End
        else -> TextAlign.Start
    }
    val fontStyle = if (el.optBoolean(WireField.ITALIC, false)) FontStyle.Italic else null
    val decorations = listOfNotNull(
        TextDecoration.Underline.takeIf { el.optBoolean(WireField.UNDERLINE, false) },
        TextDecoration.LineThrough.takeIf { el.optBoolean(WireField.STRIKETHROUGH, false) },
    )
    val decoration = if (decorations.isEmpty()) null else TextDecoration.combine(decorations)
    // monospacedDigit: Roboto (the Android system font) already draws tabular digits.
    return if (size > 0) {
        TextStyle(color = color, fontSize = size.toFloat().sp, fontWeight = weight, fontStyle = fontStyle, textAlign = align, textDecoration = decoration)
    } else {
        TextStyle(color = color, fontWeight = weight, fontStyle = fontStyle, textAlign = align, textDecoration = decoration)
    }
}

internal fun semanticTextSizeSp(style: String): Float {
    return when (style.lowercase(Locale.US)) {
        "largeTitle".lowercase(Locale.US) -> 34f
        "title", "title1" -> 28f
        "title2" -> 22f
        "title3" -> 20f
        "headline" -> 17f
        "subheadline" -> 15f
        "body" -> 16f
        "callout" -> 16f
        "footnote" -> 13f
        "caption" -> 12f
        "caption2" -> 11f
        else -> -1f
    }
}

internal fun semanticLabelProvider(context: Context): ColorProvider {
    return ColorProvider(if (surfaceIsDark(context)) Color(0xFFF2F2F7) else Color(0xFF111111))
}

internal fun semanticSecondaryProvider(context: Context): ColorProvider {
    return ColorProvider(if (surfaceIsDark(context)) Color(0xFFC7C7CC) else Color(0xFF555555))
}

/**
 * Framework media icon for a transport-glyph label (`⏮` `⏸` `▶` `⏭`): the glyphs are color
 * emoji in Noto, so buttons draw the tinted system icon instead; null for any other label.
 */
internal fun mediaIconRes(label: String): Int? = when (mediaGlyphFallback(label)) {
    "||" -> android.R.drawable.ic_media_pause
    ">" -> android.R.drawable.ic_media_play
    "|<" -> android.R.drawable.ic_media_previous
    ">|" -> android.R.drawable.ic_media_next
    else -> null
}

internal fun mediaGlyphFallback(label: String): String {
    return when (label.trim()) {
        "⏸", "❚❚", "pause" -> "||"
        "▶", "►", "play" -> ">"
        "⏮", "previous", "prev" -> "|<"
        "⏭", "next" -> ">|"
        "⏯" -> ">|"
        else -> label
    }
}

internal fun parseContentAlignment(raw: String): Alignment {
    return when (raw.lowercase(Locale.US)) {
        "center" -> Alignment.Center
        "top", "topcenter" -> Alignment.TopCenter
        "bottom", "bottomcenter" -> Alignment.BottomCenter
        "leading", "start", "centerstart", "centerleading" -> Alignment.CenterStart
        "trailing", "end", "centerend", "centertrailing" -> Alignment.CenterEnd
        "topleading", "topstart" -> Alignment.TopStart
        "toptrailing", "topend" -> Alignment.TopEnd
        "bottomleading", "bottomstart" -> Alignment.BottomStart
        "bottomtrailing", "bottomend" -> Alignment.BottomEnd
        else -> Alignment.TopStart
    }
}

internal fun parseHorizontalStackAlignment(raw: String): Alignment.Horizontal {
    return when (raw.lowercase(Locale.US)) {
        "center", "middle" -> Alignment.CenterHorizontally
        "trailing", "end", "right" -> Alignment.End
        else -> Alignment.Start
    }
}

internal fun parseVerticalStackAlignment(raw: String): Alignment.Vertical {
    return when (raw.lowercase(Locale.US)) {
        "top" -> Alignment.Top
        "bottom" -> Alignment.Bottom
        else -> Alignment.CenterVertically
    }
}

internal fun parseButtonContentAlignment(raw: String): Alignment {
    return when (raw.lowercase(Locale.US)) {
        "center", "middle" -> Alignment.Center
        "trailing", "right", "end" -> Alignment.CenterEnd
        else -> Alignment.CenterStart
    }
}

internal fun parseContentScale(mode: String): ContentScale {
    return when (mode.lowercase(Locale.US)) {
        "fill" -> ContentScale.Crop
        "fit" -> ContentScale.Fit
        "stretch" -> ContentScale.FillBounds
        // "center" (natural size, no scaling): Glance has no ContentScale.None → Fit.
        else -> ContentScale.Fit
    }
}

internal fun progressBar(percent: Int): String {
    val clamped = percent.coerceIn(0, 100)
    val blocks = (clamped / 10).coerceIn(0, 10)
    return "[" + "#".repeat(blocks) + "-".repeat(10 - blocks) + "] $clamped%"
}

internal fun colorProviderArgb(provider: ColorProvider?, context: Context, fallback: Int): Int {
    val value: Any = provider?.getColor(context) ?: return fallback
    return when (value) {
        is Color -> value.toArgb()
        is Long -> Color(value).toArgb()
        is Int -> value
        else -> fallback
    }
}

internal fun formatDateValue(raw: String, style: String): String {
    val date = parseIsoDate(raw) ?: return raw
    val now = System.currentTimeMillis()
    return when (style.lowercase(Locale.US)) {
        "time" -> SimpleDateFormat("h:mm a", Locale.US).format(date)
        "relative" -> formatRelativeSpan(date.time - now)
        "offset" -> formatDuration(date.time - now)
        "timer" -> formatDuration(date.time - now)
        else -> SimpleDateFormat("yyyy-MM-dd", Locale.getDefault()).format(date)
    }
}

internal fun formatRelativeSpan(diffMs: Long): String {
    val past = diffMs < 0
    val abs = kotlin.math.abs(diffMs)
    val sec = abs / 1000
    val min = sec / 60
    val hr = min / 60
    val day = hr / 24
    val mon = day / 30
    val yr = day / 365
    val (n, unit) = when {
        yr >= 1L -> yr to if (yr == 1L) "yr" else "yrs"
        mon >= 1L -> mon to if (mon == 1L) "mo" else "mos"
        day >= 1L -> day to if (day == 1L) "day" else "days"
        hr >= 1L -> hr to if (hr == 1L) "hr" else "hrs"
        min >= 1L -> min to if (min == 1L) "min" else "mins"
        else -> sec to if (sec == 1L) "sec" else "secs"
    }
    return if (past) "$n $unit ago" else "in $n $unit"
}

internal fun formatTimerValue(raw: String, counting: String): String {
    val date = parseIsoDate(raw) ?: return raw
    val now = System.currentTimeMillis()
    val diff = if (counting.equals("up", true)) now - date.time else date.time - now
    return formatDuration(diff)
}

internal fun formatDuration(diffMs: Long): String {
    val sign = if (diffMs < 0) "-" else ""
    val sec = kotlin.math.abs(diffMs) / 1000
    val h = sec / 3600
    val m = (sec % 3600) / 60
    val s = sec % 60
    return "%s%02d:%02d:%02d".format(Locale.US, sign, h, m, s)
}

internal fun parseIsoDate(raw: String): Date? {
    if (raw.isBlank()) return null
    val patterns = listOf(
        "yyyy-MM-dd'T'HH:mm:ss.SSSX",
        "yyyy-MM-dd'T'HH:mm:ssX",
        "yyyy-MM-dd'T'HH:mmX",
        "yyyy-MM-dd"
    )
    for (p in patterns) {
        val sdf = SimpleDateFormat(p, Locale.US).apply { timeZone = TimeZone.getTimeZone("UTC") }
        val parsed = runCatching { sdf.parse(raw) }.getOrNull()
        if (parsed != null) return parsed
    }
    return raw.toLongOrNull()?.let { Date(it) }
}

internal fun safeHost(rawUrl: String): String {
    return runCatching { Uri.parse(rawUrl).host }.getOrNull().orEmpty().ifBlank { "remote" }
}

/** Material Symbols ligature for optional Typeface draw. */
internal fun cfgHash(text: String?): String {
    if (text.isNullOrEmpty()) return "null"
    return text.hashCode().toUInt().toString(16)
}

/**
 * org.json [JSONObject.optString] returns the literal "null" when the value is JSON null.
 * Treat JSON null / "null" / "undefined" as missing so they never render as text.
 */
internal fun JSONObject.widgetString(key: String, fallback: String = ""): String {
    if (!has(key) || isNull(key)) return fallback
    val raw = opt(key) ?: return fallback
    if (raw === JSONObject.NULL) return fallback
    val s = when (raw) {
        is String -> raw
        else -> raw.toString()
    }.trim()
    if (s.isEmpty() || s.equals("null", ignoreCase = true) || s.equals("undefined", ignoreCase = true)) {
        return fallback
    }
    return s
}

/** 1 px … the screen's longer side: every bitmap size goes through here, and a JSON `1e308`
 *  (Int.MAX_VALUE px) made `Bitmap.createBitmap` throw "Dimensions … are too large". */
internal fun dpToPx(context: Context, dp: Float): Int {
    val m = context.resources.displayMetrics
    return (dp * m.density).toInt().coerceIn(1, maxOf(m.widthPixels, m.heightPixels, 1))
}
