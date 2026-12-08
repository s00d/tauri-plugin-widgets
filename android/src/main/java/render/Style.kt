package git.s00d.widgets

import android.content.Context
import android.graphics.Bitmap
import androidx.compose.runtime.Composable
import android.annotation.SuppressLint
import androidx.glance.layout.Box
import androidx.glance.layout.ContentScale
import androidx.glance.layout.HeightModifier
import androidx.glance.layout.WidthModifier
import androidx.glance.layout.fillMaxHeight
import androidx.glance.layout.fillMaxWidth
import androidx.glance.layout.wrapContentHeight
import androidx.glance.layout.wrapContentWidth
import androidx.glance.unit.Dimension
import androidx.compose.ui.unit.DpSize
import androidx.compose.ui.unit.dp
import androidx.glance.GlanceModifier
import androidx.glance.ImageProvider
import androidx.glance.LocalSize
import androidx.glance.appwidget.cornerRadius
import androidx.glance.background
import androidx.glance.semantics.contentDescription
import androidx.glance.semantics.semantics
import androidx.glance.layout.height
import androidx.glance.layout.padding
import androidx.glance.layout.width
import org.json.JSONObject
import java.util.Locale

/** The element's border / gradient / shadow: Glance's own when it is exact, else baked for its slot (a grid cell, a row share); null if none. */
@Composable
internal fun styleChrome(scope: RenderScope, el: El): Chrome? {
    solidBorderChrome(scope.context, el)?.let { return it }
    val slotSize = if (scope.slotW > 0f && scope.slotH > 0f) DpSize(scope.slotW.dp, scope.slotH.dp)
    else runCatching { LocalSize.current }.getOrNull()
    return buildStyleChromeBitmap(scope.context, GlanceInk(scope.context), el.raw, slotSize?.width?.value, slotSize?.height?.value)?.let { bakedChrome(scope.context, scope.budget.fit(it)) }
}

/**
 * Background, frame, padding, clip and semantics. [chromed]: the element sits in a chrome
 * box ([ChromeBox]), which draws the background, so it is left out here and padding goes
 * on the content inside the box.
 */
@Composable
internal fun applyCommonStyle(scope: RenderScope, modifier: GlanceModifier, el: El, chromed: Boolean = false): GlanceModifier {
    val context = scope.context
    var m = modifier
    // Screen-reader text; `privacySensitive` has no home-screen redaction on Android.
    el.str("accessibilityLabel").takeIf { it.isNotEmpty() }?.let { label ->
        m = m.semantics { contentDescription = label }
    }

    if (!chromed) {
        val bg = resolveBackgroundProvider(context, el.opt("background"))
        if (bg != null) m = m.background(bg)
    }

    val frame = el.obj("frame")
    if (frame != null || el.has(WireField.ASPECT_RATIO)) {
        val (w, h) = frameSizeDp(el)
        if (w > 0) m = m.width(w.toInt().dp)
        if (h > 0) m = m.height(h.toInt().dp)
    }

    if (!chromed) m = paddingModifier(m, el.opt("padding"))

    val explicitRadius = el.num("cornerRadius", -1.0).toFloat()
    val clipShape = el.str("clipShape", "").lowercase(Locale.US)
    val frameW = frame?.optDouble("width", -1.0)?.toFloat() ?: -1f
    val frameH = frame?.optDouble("height", -1.0)?.toFloat() ?: -1f
    val clipRadius = when {
        explicitRadius > 0f -> explicitRadius
        clipShape == "circle" -> {
            val base = listOf(frameW, frameH, el.num("size", -1.0).toFloat())
                .filter { it > 0f }
                .minOrNull() ?: 24f
            (base / 2f).coerceAtLeast(1f)
        }
        clipShape == "capsule" -> {
            val base = listOf(frameW, frameH, el.num("size", -1.0).toFloat())
                .filter { it > 0f }
                .minOrNull() ?: 28f
            (base / 2f).coerceAtLeast(1f)
        }
        // Glance clips only with a corner radius: an ellipse becomes a circle/capsule of
        // the short side (exact for square frames).
        clipShape == "ellipse" -> {
            val base = listOf(frameW, frameH, el.num("size", -1.0).toFloat())
                .filter { it > 0f }
                .minOrNull() ?: 24f
            (base / 2f).coerceAtLeast(1f)
        }
        clipShape == "rectangle" -> 0f
        else -> 0f
    }
    if (clipRadius > 0f) {
        m = m.cornerRadius(clipRadius.dp)
    }

    return m
}

/** The element's background, drawn by its [ChromeBox]: Glance modifiers for the box and the content inside it. */
internal class Chrome(val box: (GlanceModifier) -> GlanceModifier, val inside: (GlanceModifier) -> GlanceModifier = { it })

/**
 * A solid border around a solid fill, drawn by Glance itself: the box in the border colour,
 * padded by the border width, the content on the fill. Exact at any box size (corners are
 * square before API 31, as for every Glance corner radius). Null: baked chrome ([styleChrome])
 * for a gradient, a shadow, or a border with nothing to fill it.
 */
internal fun solidBorderChrome(context: Context, el: El): Chrome? {
    val border = el.obj("border") ?: return null
    val bg = el.opt("background")
    if (el.has("shadow") || (bg is JSONObject && (bg.has("colors") || bg.has("stops")))) return null
    val fill = resolveColorProvider(context, bg) ?: return null
    val color = colorProviderFromString(context, border.widgetString("color", "#FFFFFF")) ?: return null
    val width = border.optDouble("width", 1.0).toFloat().coerceAtLeast(1f)
    val radius = el.num("cornerRadius", 0.0).toFloat() - width
    return Chrome(
        box = { it.background(color).padding(width.dp) },
        inside = { m -> m.background(fill).let { if (radius > 0f) it.cornerRadius(radius.dp) else it } },
    )
}

/**
 * Baked chrome as Glance's own background image (an ImageView beside the content in a box),
 * stretched to the box. Its density is set so its short side asks for 1 px (0 would draw
 * nothing), else the box would grow to the bitmap's size (the whole slot).
 * ponytail: border and radius are baked at the slot size and scale with the box; exact only
 * for [solidBorderChrome]. Nine slices would need a container RemoteViews can't give Glance content.
 */
internal fun bakedChrome(context: Context, bitmap: Bitmap): Chrome {
    bitmap.density = minOf(bitmap.width, bitmap.height) * context.resources.displayMetrics.densityDpi
    return Chrome(box = { it.background(ImageProvider(bitmap), ContentScale.FillBounds) })
}

/**
 * [chrome] behind [content], sized by the content alone, in a Glance box. Not an
 * AndroidRemoteViews container: Glance numbers the views inside one from scratch, and a
 * RemoteViews action finds its view by id in the whole tree, so a later sibling's action hit
 * a view inside the box ("doesn't have method: setHeight(int)", "Problem loading widget").
 * [modifier] is the element's outer style; an axis it leaves unset wraps explicitly (from
 * API 33 Glance's own default for this wrapper is fill). [content] gets the inner modifier:
 * padding, and fill on each axis the box does not wrap (Glance turns a wrapping parent of a
 * filling child into a filling one, so an inner fill on a wrapped axis would stretch it again).
 */
@Composable
internal fun ChromeBox(el: El, chrome: Chrome, modifier: GlanceModifier, content: @Composable (GlanceModifier) -> Unit) {
    val w = lastDimension(modifier, width = true)
    val h = lastDimension(modifier, width = false)
    var outer = modifier
    if (w == null) outer = outer.wrapContentWidth()
    if (h == null) outer = outer.wrapContentHeight()
    var inner: GlanceModifier = GlanceModifier
    if (w != null && w !is Dimension.Wrap) inner = inner.fillMaxWidth()
    if (h != null && h !is Dimension.Wrap) inner = inner.fillMaxHeight()
    Box(chrome.box(outer)) {
        content(paddingModifier(chrome.inside(inner), el.opt("padding")))
    }
}

/**
 * The width (or height) [m] sets, or null; the last one wins, as in Glance.
 * ponytail: Width/HeightModifier are Glance library-group API (pinned 1.2.0); a Glance bump
 * that moves them breaks this at compile time, not silently.
 */
@SuppressLint("RestrictedApi")
private fun lastDimension(m: GlanceModifier, width: Boolean): Dimension? {
    var dim: Dimension? = null
    m.foldIn(Unit) { _, e ->
        if (width && e is WidthModifier) dim = e.width
        if (!width && e is HeightModifier) dim = e.height
    }
    return dim
}

/** Number or per-edge `{top, leading, …}` → padding (shared by `padding` and `margin`). */
internal fun paddingModifier(modifier: GlanceModifier, p: Any?): GlanceModifier = when (p) {
    is Number -> modifier.padding(p.toInt().dp)
    is JSONObject -> modifier.padding(
        start = p.optDouble("leading", p.optDouble("start", 0.0)).toInt().dp,
        top = p.optDouble("top", 0.0).toInt().dp,
        end = p.optDouble("trailing", p.optDouble("end", 0.0)).toInt().dp,
        bottom = p.optDouble("bottom", 0.0).toInt().dp,
    )
    else -> modifier
}

/**
 * Fixed frame size in dp (-1 = unset). Glance has no min-size or aspect-ratio modifier:
 * `minWidth` / `minHeight` stand in for a missing width / height on intrinsic-less
 * elements (shape, image), and `aspectRatio` (w/h) derives the missing side from the other.
 */
internal fun frameSizeDp(el: El): Pair<Double, Double> {
    val frame = el.obj("frame")
    var w = frame?.optDouble("width", -1.0) ?: -1.0
    var h = frame?.optDouble("height", -1.0) ?: -1.0
    if (el.type == "shape" || el.type == "image") {
        if (w <= 0) w = frame?.optDouble("minWidth", -1.0) ?: -1.0
        if (h <= 0) h = frame?.optDouble("minHeight", -1.0) ?: -1.0
    }
    val ratio = el.num(WireField.ASPECT_RATIO, -1.0)
    if (ratio > 0) {
        if (w > 0 && h <= 0) h = w / ratio
        else if (h > 0 && w <= 0) w = h * ratio
    }
    return w.coerceAtMost(MAX_FRAME_DP) to h.coerceAtMost(MAX_FRAME_DP)
}

/**
 * Lowers every `frame` length of the tree to [MAX_FRAME_DP], once per render: frames are read
 * raw in many places (chrome, chart, gauge, text width), and a huge one made them throw.
 */
internal fun clampFrames(node: Any?) {
    when (node) {
        is JSONObject -> {
            node.optJSONObject("frame")?.let { f ->
                for (k in f.keys()) {
                    val v = f.opt(k)
                    if (v is Number && v.toDouble() > MAX_FRAME_DP) f.put(k, MAX_FRAME_DP)
                }
            }
            for (k in node.keys()) clampFrames(node.opt(k))
        }
        is org.json.JSONArray -> for (i in 0 until node.length()) clampFrames(node.opt(i))
    }
}
