package git.s00d.widgets

import android.content.Context
import android.graphics.Bitmap
import android.net.Uri
import androidx.glance.ImageProvider
import androidx.glance.appwidget.ImageProvider
import org.json.JSONObject
import java.io.File
import java.util.Locale

/** Where an image element's pixels may come from, in read order (ADR 0008 §3). */
internal sealed class ImageSrc {
    /** `asset` names an app drawable. */
    class Bundled(val id: Int) : ImageSrc()
    /** `asset` is a key in the image store. */
    class Store(val file: File) : ImageSrc()
    /** Plugin-cached download of `url`. */
    class LocalPath(val path: String) : ImageSrc()
    class Data(val raw: String) : ImageSrc()
    class Url(val url: String) : ImageSrc()
}

/** The sources an image element names, in read order: drawable, store, cached download, `data`, `url`. */
internal fun imageSources(
    context: Context,
    el: JSONObject,
    drawable: (String) -> Int = { assetDrawableId(context, it) },
): List<ImageSrc> {
    val out = mutableListOf<ImageSrc>()
    val asset = el.widgetString("asset", "")
    if (asset.isNotBlank()) {
        drawable(asset).takeIf { it != 0 }?.let { out += ImageSrc.Bundled(it) }
        ImageStore.file(context, asset)?.let { out += ImageSrc.Store(it) }
    }
    el.widgetString("localPath", "").takeIf { it.isNotBlank() }?.let { out += ImageSrc.LocalPath(it) }
    el.widgetString("data", "").takeIf { it.isNotBlank() }?.let { out += ImageSrc.Data(it) }
    el.widgetString("url", "").takeIf { it.isNotBlank() }?.let { out += ImageSrc.Url(it) }
    return out
}

internal fun imageProviderFromElement(
    context: Context,
    el: JSONObject,
    keyguard: Boolean = false,
    /** Bitmap budget of the composition ([BitmapBudget.fit]); URIs and resources cost nothing. */
    fit: (Bitmap) -> Bitmap = { it },
): ImageProvider? {
    val px = imageTargetPx(context, el)
    for (src in imageSources(context, el)) {
        when (src) {
            is ImageSrc.Bundled -> return ImageProvider(src.id)
            is ImageSrc.Store -> decodeBoundedFile(src.file.path, px)?.let { return ImageProvider(fit(clipImageBitmap(context, el, it))) }
            // Plugin-cached download: a content URI the launcher decodes itself, so a photo does
            // not count against the RemoteViews bitmap budget. Bitmap when no provider / grant, and
            // on a lock-screen host: SystemUI is no HOME app and gets no grant.
            is ImageSrc.LocalPath -> {
                if (!keyguard) cachedImageUri(context, src.path)?.let { return ImageProvider(it) }
                decodeBoundedFile(src.path, px)?.let { return ImageProvider(fit(it)) }
            }
            is ImageSrc.Data -> decodeBase64Bitmap(src.raw, px)?.let { return ImageProvider(fit(clipImageBitmap(context, el, it))) }
            is ImageSrc.Url -> {
                val url = src.url
                val bmp = when {
                    url.startsWith("data:", true) -> decodeBase64Bitmap(url, px)
                    url.startsWith("file://") -> Uri.parse(url).path.orEmpty().takeIf { it.isNotBlank() }?.let { decodeBoundedFile(it, px) }
                    url.startsWith("/") -> decodeBoundedFile(url, px)
                    else -> null // http(s): drawn from `localPath` once the plugin cached it
                }
                bmp?.let { return ImageProvider(fit(clipImageBitmap(context, el, it))) }
            }
        }
    }

    val systemName = el.widgetString("systemName", "")
    if (systemName.isNotBlank()) {
        resolveSystemImageProvider(context, systemName)?.let { return it }
    }

    return null
}

/** App drawable for an image `asset` (`My-Logo` → `my_logo`, Android's resource-name rule); 0 when none. */
@android.annotation.SuppressLint("DiscouragedApi") // the resource lives in the app, looked up by name
internal fun assetDrawableId(context: Context, asset: String): Int {
    val name = asset.trim().lowercase(Locale.US).replace('-', '_')
    if (name.isEmpty()) return 0
    return context.resources.getIdentifier(name, "drawable", context.packageName)
}

internal fun resolveSystemImageProvider(context: Context, systemName: String): ImageProvider? =
    systemIconResId(context, systemName, mipmap = true).takeIf { it != 0 }?.let { ImageProvider(it) }

/**
 * Drawable id for a symbol name (`play.fill` → `play.fill`, `play_fill`, …) in the app, then
 * the framework; 0 when none. [mipmap] also searches app mipmaps (not for notification icons).
 */
@android.annotation.SuppressLint("DiscouragedApi") // the resource lives in the app, looked up by name
internal fun systemIconResId(context: Context, systemName: String, mipmap: Boolean = false): Int =
    // Resource ids are fixed for the process: up to 12 name lookups per icon, each a few ms
    // on a slow phone, ran on every activity update (3 action icons: ~15 ms of a 35 ms build).
    SYSTEM_ICON_IDS.getOrPut("${context.packageName}|$mipmap|$systemName") { lookUpSystemIconResId(context, systemName, mipmap) }

private val SYSTEM_ICON_IDS = java.util.concurrent.ConcurrentHashMap<String, Int>()

@android.annotation.SuppressLint("DiscouragedApi")
private fun lookUpSystemIconResId(context: Context, systemName: String, mipmap: Boolean): Int {
    val candidates = mutableListOf<String>()
    val normalized = systemName.trim()
    if (normalized.isNotBlank()) {
        candidates += normalized
        candidates += normalized.replace('.', '_')
        candidates += normalized.replace('-', '_')
        candidates += normalized.replace('.', '_').replace('-', '_')
    }

    for (name in candidates.distinct()) {
        val appDrawable = context.resources.getIdentifier(name, "drawable", context.packageName)
        if (appDrawable != 0) return appDrawable
        if (mipmap) {
            val appMipmap = context.resources.getIdentifier(name, "mipmap", context.packageName)
            if (appMipmap != 0) return appMipmap
        }

        val androidDrawable = context.resources.getIdentifier(name, "drawable", "android")
        if (androidDrawable != 0) return androidDrawable
    }
    return 0
}

