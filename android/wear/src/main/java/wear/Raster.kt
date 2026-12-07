package git.s00d.widgets.wear

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.Base64
import git.s00d.widgets.FixedInk
import git.s00d.widgets.WireLimits
import git.s00d.widgets.drawCanvasBitmap
import git.s00d.widgets.drawChartBitmap
import git.s00d.widgets.drawShapeBitmap
import git.s00d.widgets.drawSystemIconBitmap
import git.s00d.widgets.buildStyleChromeBitmap
import git.s00d.widgets.encodeForWatch
import org.json.JSONObject
import java.io.ByteArrayOutputStream

/**
 * The pixels of every element a ProtoLayout cannot draw natively (ADR 0014 §7): charts,
 * canvases, path shapes, gradients, `systemName` glyphs and images (blob, `data:`). One
 * instance per render: it spends [budgetBytes] of inline image bytes (a bitmap that does not
 * fit is downscaled until it does, else left out and traced). Ids are the bytes' sha, so an
 * unchanged image keeps its resource id.
 */
class Raster(
    private val ctx: Context,
    /** Bytes of a blob ref of the placement (`image:asset:<key>`, `image:url:<url>`); null when missing. */
    private val blob: (ref: String) -> ByteArray?,
    private var budgetBytes: Int = WireLimits.WATCH_TILE_IMAGE_BUDGET,
    private val trace: (String, String) -> Unit = { _, _ -> },
) {
    data class Inline(val bytes: ByteArray, val wPx: Int, val hPx: Int, val id: String) {
        override fun equals(other: Any?) = other is Inline && id == other.id
        override fun hashCode() = id.hashCode()
    }

    private val ink = FixedInk(dark = true)
    /** Every image of this render by id (the tile's resources). */
    val images = LinkedHashMap<String, Inline>()

    private fun png(b: Bitmap): ByteArray = ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()

    /** Encoded bytes → an inline image within the budget; null when it cannot fit. */
    private fun admit(bytes: ByteArray, what: String): Inline? {
        val id = Blobs.sha256(bytes)
        images[id]?.let { return it }
        var b = bytes
        var opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(b, 0, b.size, opts)
        if (opts.outWidth <= 0) {
            trace(what, "undecodable")
            return null
        }
        while (b.size > budgetBytes) {
            val bmp = BitmapFactory.decodeByteArray(b, 0, b.size) ?: return null
            if (bmp.width < 8 || bmp.height < 8) {
                trace(what, "over the tile image budget")
                return null
            }
            b = png(Bitmap.createScaledBitmap(bmp, bmp.width / 2, bmp.height / 2, true))
            trace(what, "downscaled to fit the tile image budget")
        }
        opts = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(b, 0, b.size, opts)
        budgetBytes -= b.size
        val inline = Inline(b, opts.outWidth, opts.outHeight, if (b === bytes) id else Blobs.sha256(b))
        images[inline.id] = inline
        return inline
    }

    private fun bitmap(b: Bitmap?, what: String): Inline? = b?.let { admit(png(it), what) }

    /** The element's pixels at the slot size (dp), or null (traced). */
    fun image(el: JSONObject, slotWDp: Float, slotHDp: Float): Inline? {
        val type = el.optString("type")
        return when (type) {
            "chart" -> bitmap(drawChartBitmap(ctx, ink, el, slotWDp, slotHDp), "chart")
            "canvas" -> bitmap(drawCanvasBitmap(ctx, ink, el), "canvas")
            "shape" -> bitmap(drawShapeBitmap(ctx, ink, el, maxOf(slotWDp, slotHDp, 1f).toInt(), slotWDp, slotHDp), "shape")
            "image" -> imageEl(el, slotWDp, slotHDp)
            else -> null
        }
    }

    private fun imageEl(el: JSONObject, wDp: Float, hDp: Float): Inline? {
        val asset = el.optString("asset")
        if (asset.isNotEmpty()) blob(Blobs.IMAGE_ASSET + asset)?.let { return admit(it, "image") }
        val data = el.optString("data")
        if (data.isNotEmpty()) decodeData(data)?.let { return admit(it, "image") }
        val url = el.optString("url")
        if (url.startsWith("data:", ignoreCase = true)) decodeData(url)?.let { return admit(it, "image") }
        if (url.startsWith("http://") || url.startsWith("https://")) blob(Blobs.IMAGE_URL + url)?.let { return admit(it, "image") }
        val name = el.optString("systemName")
        if (name.isNotEmpty()) {
            val argb = ink.color(el.opt("color")) ?: ink.color("label") ?: android.graphics.Color.WHITE
            val sizeDp = maxOf(wDp, hDp).takeIf { it > 0 }?.toInt() ?: el.optDouble("size", 24.0).toInt()
            return bitmap(drawSystemIconBitmap(ctx, name, sizeDp.coerceIn(8, 96), argb), "image")
        }
        trace("image", "no source on the watch yet")
        return null
    }

    private fun decodeData(raw: String): ByteArray? {
        val b64 = raw.substringAfter("base64,", raw)
        val bytes = runCatching { Base64.decode(b64, Base64.DEFAULT) }.getOrNull() ?: return null
        return encodeForWatch(bytes)
    }

    /** A gradient (or bordered / shadowed) background of [el] at the slot size, else null. */
    fun chrome(el: JSONObject, wDp: Float, hDp: Float): Inline? {
        val bg = el.opt("background")
        val needs = (bg is JSONObject && (bg.has("colors") || bg.has("stops"))) || el.has("shadow") || el.has("border")
        if (!needs || wDp <= 0f || hDp <= 0f) return null
        return bitmap(runCatching { buildStyleChromeBitmap(ctx, ink, el, wDp, hDp) }.getOrNull(), "background")
    }
}
