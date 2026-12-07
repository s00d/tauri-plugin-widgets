package git.s00d.widgets.wear

import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.net.Uri
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationText
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.LongTextComplicationData
import androidx.wear.watchface.complications.data.MonochromaticImage
import androidx.wear.watchface.complications.data.MonochromaticImageComplicationData
import androidx.wear.watchface.complications.data.NoDataComplicationData
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.RangedValueComplicationData
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.data.SmallImage
import androidx.wear.watchface.complications.data.SmallImageComplicationData
import androidx.wear.watchface.complications.data.SmallImageType
import git.s00d.widgets.Resolve
import org.json.JSONObject
import java.util.Locale

/**
 * The complication surface (ADR 0014 §5.3, §8): per complication instance the `complication`
 * slot of its placement (the picker's selection, else the service's default, else the first
 * placement that has a slot), resolved with env `{platform:"wearos", family:"complication"}`
 * and built as the requested type. Selections are [WatchMirror]'s.
 */
class ComplicationSurface(
    private val ctx: Context,
    private val mirror: WatchMirror,
    private val blobs: BlobStore,
    private val now: () -> Long = System::currentTimeMillis,
    private val log: (String) -> Unit = { android.util.Log.i(PhoneMirror.TAG, it) },
) {
    /** The data of complication [instanceId] as [type]. */
    fun request(instanceId: Int, type: ComplicationType, default: Placement? = null): ComplicationData {
        val maps = mirror.maps()
        WearSourceWorker.enqueueDue(ctx, maps, now())
        val p = placement(instanceId, maps, default) ?: return NoDataComplicationData()
        val map = maps.getValue(p.group)
        val extras = WearWire.storedExtras(map)
        val blob = { sha: String -> blobs.file(sha)?.readBytes() }
        return data(type, p, slot(p, map, WatchSource.data(ctx, p, map, blob).first)) { ref -> extras.blobs[ref]?.let(blob) }
    }

    /** The placement complication [instanceId] shows: its selection, [default], or the first with a `complication` slot. */
    fun placement(instanceId: Int, maps: Map<String, Map<String, String>>, default: Placement? = null): Placement? {
        val all = Placements.all(maps)
        mirror.selection(SURFACE, instanceId)?.takeIf { it in all }?.let { return it }
        default?.takeIf { it in all }?.let { return it }
        return all.firstOrNull { p -> config(p, maps.getValue(p.group))?.optJSONObject("complication") != null }
    }

    /** `onComplicationDeactivated`: the slot's selection goes. */
    fun deactivated(instanceId: Int) {
        mirror.select(SURFACE, instanceId, null)
        log("complication $instanceId deactivated")
    }

    private fun config(p: Placement, map: Map<String, String>): JSONObject? =
        Resolve.json(Placements.configText(map, p.widgetId, p.instance)) as? JSONObject

    /** The resolved slot of [p] (null without one). */
    private fun slot(p: Placement, map: Map<String, String>, fetched: Any?): JSONObject? {
        val config = config(p, map) ?: return null
        val c = Placements.context(map, config, p.widgetId, p.instance, now(), Locale.getDefault().toLanguageTag(),
            Placements.env(FAMILY), fetched)
        return Resolve.complication(config, c)
    }

    /**
     * [slot] (resolved) of [p] as [type] (§8 table): text types need `text`, ranged a numeric
     * `value`, image types an `icon`; anything missing is `NoData`. [blob] reads an image ref.
     */
    fun data(type: ComplicationType, p: Placement, slot: JSONObject?, blob: (String) -> ByteArray?): ComplicationData {
        slot ?: return NoDataComplicationData()
        val text = str(slot, "text")
        val title = str(slot, "title")
        val description = plain(listOfNotNull(title, text).joinToString(" ").ifEmpty { Placements.title(p, mirror.maps()) })
        val tap = tapIntent(p, slot.optJSONObject("tap"))
        val iconRaw = slot.optJSONObject("icon")
        val glyph = iconRaw != null && !photo(iconRaw, blob)
        // Monochromatic: a glyph only (a tinted photo is a white blob); its `systemName`, not the image.
        val mono = (iconRaw?.opt("systemName") as? String)?.takeIf { it.isNotEmpty() }
            ?.let { icon(JSONObject().put("systemName", it), ICON_DP, white = true, blob = blob) }
            ?.let { MonochromaticImage.Builder(it).build() }
        val small = iconRaw?.let { icon(it, SMALL_DP, white = false, blob = blob) }
            ?.let { SmallImage.Builder(it, if (glyph) SmallImageType.ICON else SmallImageType.PHOTO).build() }
        return when (type) {
            ComplicationType.SHORT_TEXT -> text?.let {
                ShortTextComplicationData.Builder(plain(it), description).setTitle(title?.let(::plain))
                    .setMonochromaticImage(mono).setTapAction(tap).build()
            }
            ComplicationType.LONG_TEXT -> text?.let {
                LongTextComplicationData.Builder(plain(it), description).setTitle(title?.let(::plain))
                    .setMonochromaticImage(mono).setSmallImage(small).setTapAction(tap).build()
            }
            ComplicationType.RANGED_VALUE -> (slot.opt("value") as? Number)?.toFloat()?.let { v ->
                val min = slot.optDouble("min", 0.0).toFloat()
                val max = slot.optDouble("max", 1.0).toFloat().let { if (it > min) it else min + 1f }
                RangedValueComplicationData.Builder(v.coerceIn(min, max), min, max, description)
                    .setText(text?.let(::plain)).setTitle(title?.let(::plain))
                    .setMonochromaticImage(mono).setTapAction(tap).build()
            }
            ComplicationType.MONOCHROMATIC_IMAGE -> mono?.let {
                MonochromaticImageComplicationData.Builder(it, description).setTapAction(tap).build()
            }
            ComplicationType.SMALL_IMAGE -> small?.let {
                SmallImageComplicationData.Builder(it, description).setTapAction(tap).build()
            }
            else -> null
        } ?: NoDataComplicationData()
    }

    /** Whether [Raster] draws [icon] from an image (as it picks: stored asset, data, url) rather than its glyph. */
    private fun photo(icon: JSONObject, blob: (String) -> ByteArray?): Boolean {
        val asset = icon.optString("asset")
        val url = icon.optString("url")
        return (asset.isNotEmpty() && blob(Blobs.IMAGE_ASSET + asset) != null) ||
            icon.optString("data").isNotEmpty() || url.startsWith("data:", ignoreCase = true) ||
            ((url.startsWith("http://") || url.startsWith("https://")) && blob(Blobs.IMAGE_URL + url) != null)
    }

    private fun str(o: JSONObject, k: String): String? = (o.opt(k) as? String)?.takeIf { it.isNotEmpty() }

    private fun plain(s: String): ComplicationText = PlainComplicationText.Builder(s).build()

    /** The slot's icon drawn by [Raster] (a glyph white for the monochromatic slot; images as they are). */
    private fun icon(raw: JSONObject, sizeDp: Float, white: Boolean, blob: (String) -> ByteArray?): Icon? {
        val el = JSONObject(raw.toString()).put("type", "image").put("size", sizeDp.toDouble())
        if (white) el.put("color", "#FFFFFF")
        val inline = Raster(ctx, blob, trace = { t, m -> log("complication icon $t: $m") }).image(el, sizeDp, sizeDp) ?: return null
        val bmp = BitmapFactory.decodeByteArray(inline.bytes, 0, inline.bytes.size) ?: return null
        return Icon.createWithBitmap(bmp)
    }

    /** The slot's `tap` as a broadcast to [TauriComplicationTapReceiver]; without one the watch app at [p]. */
    private fun tapIntent(p: Placement, tap: JSONObject?): PendingIntent {
        val flags = PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        if (tap == null || tap.length() == 0) return PendingIntent.getActivity(ctx, p.key().hashCode(), WatchApp.open(ctx, p), flags)
        val intent = Intent(ctx, TauriComplicationTapReceiver::class.java).setData(tapUri(WearTap.encode(p, tap)))
        return PendingIntent.getBroadcast(ctx, 0, intent, flags)
    }

    companion object {
        const val SURFACE = "complication"
        const val FAMILY = "complication"
        const val TAP_SCHEME = "tauri-wear"
        private const val TAP_HOST = "tap"
        private const val ICON_DP = 24f
        private const val SMALL_DP = 48f

        /** `tauri-wear://tap/<WearTap id>`: one URI per tap, so their pending intents stay apart. */
        fun tapUri(id: String): Uri = Uri.Builder().scheme(TAP_SCHEME).authority(TAP_HOST).appendPath(id).build()

        fun tapId(uri: Uri?): String? = uri?.takeIf { it.scheme == TAP_SCHEME && it.authority == TAP_HOST }?.lastPathSegment
    }
}
