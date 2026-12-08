package git.s00d.widgets

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Path
import android.graphics.RectF
import android.util.Base64
import org.json.JSONObject
import java.util.Collections
import java.util.Locale

// Bitmap decode and clip shared by the phone widget and the watch (ADR 0014, core).

// accessOrder LRU — all get/put/evict must run under the same lock
val BASE64_CACHE: MutableMap<Int, Bitmap> =
    Collections.synchronizedMap(LinkedHashMap(64, 0.75f, true))

/** Longest side of a decoded widget image. RemoteViews reject bitmaps above the
 *  screen-size memory budget, and a full-resolution photo is far above it. */
const val MAX_IMAGE_PX = 1024

/** Pixels an image element is drawn at: its `size` (dp, default 24), at most [MAX_IMAGE_PX]. */
fun imageTargetPx(context: Context, el: JSONObject): Int =
    dpToPx(context, el.optDouble("size", 24.0).toFloat()).coerceIn(1, MAX_IMAGE_PX)

/** Options with the largest `inSampleSize` that keeps the short side at least [targetPx]
 *  and the long side within [MAX_IMAGE_PX]. */
fun boundedOptions(targetPx: Int, probe: (BitmapFactory.Options) -> Unit): BitmapFactory.Options {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    probe(bounds)
    val short = minOf(bounds.outWidth, bounds.outHeight)
    val long = maxOf(bounds.outWidth, bounds.outHeight)
    var sample = 1
    while (short / (sample * 2) >= targetPx || long / sample > MAX_IMAGE_PX) {
        sample *= 2
    }
    return BitmapFactory.Options().apply { inSampleSize = sample }
}

fun decodeBoundedFile(path: String, targetPx: Int): Bitmap? =
    BitmapFactory.decodeFile(path, boundedOptions(targetPx) { BitmapFactory.decodeFile(path, it) })

/**
 * `clipShape` / `cornerRadius` baked into an image bitmap at its `size` (dp), scaled per
 * `contentMode` (fill = center crop). Glance clips only through the view outline, which
 * needs API 31+ and a hardware canvas; a baked mask holds everywhere. Unclipped → [src].
 */
fun clipImageBitmap(context: Context, el: JSONObject, src: Bitmap): Bitmap {
    val shape = el.widgetString("clipShape", "").lowercase(Locale.US)
    val radiusDp = el.optDouble("cornerRadius", 0.0).toFloat()
    if (shape !in setOf("circle", "ellipse", "capsule") && radiusDp <= 0f) return src
    val s = dpToPx(context, el.optDouble("size", 24.0).toFloat())
    val out = Bitmap.createBitmap(s, s, Bitmap.Config.ARGB_8888)
    val canvas = Canvas(out)
    val box = RectF(0f, 0f, s.toFloat(), s.toFloat())
    val r = if (radiusDp > 0f && shape !in setOf("circle", "ellipse", "capsule")) radiusDp * context.resources.displayMetrics.density else s / 2f
    canvas.clipPath(Path().apply { addRoundRect(box, r, r, Path.Direction.CW) })
    val fill = el.widgetString("contentMode", "fit").equals("fill", true)
    val scale = if (fill) maxOf(s.toFloat() / src.width, s.toFloat() / src.height) else minOf(s.toFloat() / src.width, s.toFloat() / src.height)
    val w = src.width * scale
    val h = src.height * scale
    canvas.drawBitmap(src, null, RectF((s - w) / 2f, (s - h) / 2f, (s + w) / 2f, (s + h) / 2f), Paint(Paint.FILTER_BITMAP_FLAG))
    return out
}

/** Bitmap of base64 / data URI [raw], sampled for [targetPx] (cached per both). */
fun decodeBase64Bitmap(raw: String, targetPx: Int): Bitmap? {
    val key = raw.hashCode() * 31 + targetPx
    synchronized(BASE64_CACHE) {
        BASE64_CACHE[key]?.let { return it }
    }

    val normalized = if (raw.startsWith("data:", true)) {
        raw.substringAfter(',', missingDelimiterValue = "").trim()
    } else {
        raw.trim()
    }
    if (normalized.isEmpty()) return null
    val bytes = runCatching {
        Base64.decode(normalized, Base64.DEFAULT)
    }.recoverCatching {
        Base64.decode(normalized, Base64.URL_SAFE or Base64.NO_WRAP)
    }.getOrNull() ?: return null
    val bmp = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, boundedOptions(targetPx) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size, it) }) ?: return null
    // Upscale tiny (1×1) fixtures so Glance Image sizing is visible.
    val out = if (bmp.width <= 2 || bmp.height <= 2) {
        Bitmap.createScaledBitmap(bmp, 32.coerceAtLeast(bmp.width * 16), 32.coerceAtLeast(bmp.height * 16), false)
    } else bmp
    synchronized(BASE64_CACHE) {
        BASE64_CACHE[key] = out
        while (BASE64_CACHE.size > 80) {
            val first = BASE64_CACHE.keys.firstOrNull() ?: break
            BASE64_CACHE.remove(first)
        }
    }
    return out
}


/**
 * The bytes a watch stores for an image (ADR 0014 §7): decoded, downscaled to
 * `WATCH_IMAGE_MAX_PX` on the long side, re-encoded (PNG when it has alpha, else JPEG q85) and
 * halved until at most `WATCH_IMAGE_MAX_BYTES`; null when it does not decode.
 */
fun encodeForWatch(bytes: ByteArray): ByteArray? {
    val maxPx = WireLimits.WATCH_IMAGE_MAX_PX.toInt()
    val opts = boundedOptions(maxPx) { BitmapFactory.decodeByteArray(bytes, 0, bytes.size, it) }
    val decoded = BitmapFactory.decodeByteArray(bytes, 0, bytes.size, opts) ?: return null
    var side = minOf(maxPx, maxOf(decoded.width, decoded.height))
    while (true) {
        val scale = side.toFloat() / maxOf(decoded.width, decoded.height)
        val w = (decoded.width * scale).toInt().coerceAtLeast(1)
        val h = (decoded.height * scale).toInt().coerceAtLeast(1)
        val bmp = if (w == decoded.width && h == decoded.height) decoded else Bitmap.createScaledBitmap(decoded, w, h, true)
        val out = java.io.ByteArrayOutputStream()
        if (bmp.hasAlpha()) bmp.compress(Bitmap.CompressFormat.PNG, 100, out) else bmp.compress(Bitmap.CompressFormat.JPEG, 85, out)
        if (out.size() <= WireLimits.WATCH_IMAGE_MAX_BYTES || side <= 1) return out.toByteArray()
        side /= 2
    }
}
