package git.s00d.widgets

import android.content.Context
import android.view.View
import android.widget.RemoteViews
import androidx.compose.runtime.Composable
import androidx.glance.appwidget.AndroidRemoteViews
import android.annotation.SuppressLint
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

/** Border / gradient / shadow baked for the element's own slot (a grid cell, a row share), or null. */
@Composable
internal fun styleChrome(scope: RenderScope, el: El): StyleChrome? {
    val slotSize = if (scope.slotW > 0f && scope.slotH > 0f) DpSize(scope.slotW.dp, scope.slotH.dp)
    else runCatching { LocalSize.current }.getOrNull()
    val chrome = buildStyleChromeBitmap(scope.context, el.raw, slotSize) ?: return null
    // Slices are a few px each: only a stretched bitmap counts against the budget.
    return if (chrome.inset > 0) chrome else StyleChrome(scope.budget.fit(chrome.bitmap), 0)
}

private val CHROME_SLICES = intArrayOf(
    R.id.tauri_chrome_tl, R.id.tauri_chrome_t, R.id.tauri_chrome_tr,
    R.id.tauri_chrome_l, R.id.tauri_chrome_c, R.id.tauri_chrome_r,
    R.id.tauri_chrome_bl, R.id.tauri_chrome_b, R.id.tauri_chrome_br,
)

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

/**
 * [chrome] behind [content], sized by the content alone (`tauri_chrome.xml`): a Glance
 * `background(ImageProvider)` would grow the box to the bitmap's size, the whole slot.
 * [modifier] is the element's outer style; an axis it leaves unset wraps explicitly (from
 * API 33 Glance's own default for this wrapper is fill). [content] gets the inner modifier:
 * padding, and fill on each axis the box does not wrap (Glance turns a wrapping parent of a
 * filling child into a filling one, so an inner fill on a wrapped axis would stretch it again).
 */
@Composable
internal fun ChromeBox(scope: RenderScope, el: El, chrome: StyleChrome, modifier: GlanceModifier, content: @Composable (GlanceModifier) -> Unit) {
    val rv = RemoteViews(scope.context.packageName, R.layout.tauri_chrome)
    if (chrome.inset > 0) {
        rv.setViewVisibility(R.id.tauri_chrome_slices, View.VISIBLE)
        nineSlices(chrome.bitmap, chrome.inset).forEachIndexed { i, b -> rv.setImageViewBitmap(CHROME_SLICES[i], b) }
    } else {
        rv.setViewVisibility(R.id.tauri_chrome_fill, View.VISIBLE)
        rv.setImageViewBitmap(R.id.tauri_chrome_fill, chrome.bitmap)
    }
    val w = lastDimension(modifier, width = true)
    val h = lastDimension(modifier, width = false)
    var outer = modifier
    if (w == null) outer = outer.wrapContentWidth()
    if (h == null) outer = outer.wrapContentHeight()
    var inner: GlanceModifier = GlanceModifier
    if (w != null && w !is Dimension.Wrap) inner = inner.fillMaxWidth()
    if (h != null && h !is Dimension.Wrap) inner = inner.fillMaxHeight()
    AndroidRemoteViews(rv, R.id.tauri_chrome_content, outer) {
        content(paddingModifier(inner, el.opt("padding")))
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
    return w to h
}
