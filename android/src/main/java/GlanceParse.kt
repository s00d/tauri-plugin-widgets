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
import java.util.Locale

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
    // An invalid side makes the whole pair unset, as on Apple and the desktop (pinned too).
    val day = parseColor(context, light) ?: return null
    val night = parseColor(context, dark) ?: return null
    WIDGET_SURFACE_DARK.get()?.let { pinned -> return colorProviderFromString(context, if (pinned) dark else light) }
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

internal fun parseColor(context: Context, raw: String): Color? =
    Colors.argb(raw, surfaceIsDark(context))?.let { Color(it) }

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

internal fun safeHost(rawUrl: String): String {
    return runCatching { Uri.parse(rawUrl).host }.getOrNull().orEmpty().ifBlank { "remote" }
}

/** Material Symbols ligature for optional Typeface draw. */
internal fun cfgHash(text: String?): String {
    if (text.isNullOrEmpty()) return "null"
    return text.hashCode().toUInt().toString(16)
}

/** [Ink] of a Glance render: the plugin's colour providers (resource colours follow the
 *  launcher's night mode and accent) and [WIDGET_SURFACE_DARK]. */
internal class GlanceInk(private val context: Context) : Ink {
    override val dark: Boolean get() = surfaceIsDark(context)
    override fun color(value: Any?): Int? = resolveColorProvider(context, value)?.let { colorProviderArgb(it, context, 0) }
    override fun background(value: Any?): Int? = resolveBackgroundProvider(context, value)?.getColor(context)?.toArgb()
}
