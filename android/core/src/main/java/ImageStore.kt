package git.s00d.widgets

import android.content.Context
import java.io.ByteArrayOutputStream
import java.io.File
import java.net.HttpURLConnection
import java.net.URL
import java.util.Locale

/**
 * Image store (ADR 0008 §3) on Android: `filesDir/widget-images`, one file per key (the key
 * lowercased). The Rust core writes it (`preloadImages` / `clearImages`); widgets only read.
 */
object ImageStore {
    private val KEY = Regex("[A-Za-z0-9_-][A-Za-z0-9._-]{0,63}")

    fun dir(context: Context): File = File(context.filesDir, "widget-images")

    /** The stored file for [key], or null when the key is invalid or nothing is stored. */
    fun file(context: Context, key: String): File? {
        if (!KEY.matches(key)) return null
        return File(dir(context), key.lowercase(Locale.ROOT)).takeIf { it.isFile }
    }

    /**
     * The plugin's download cache file of an http(s) image [url] (`cacheDir/tauri_widget_images`,
     * sha256 of the url plus an extension guessed from it); null for any other url. The plugin
     * writes it ([WidgetBridgePlugin] `cacheImageFromUrl`); the Wear OS phone mirror reads it.
     */
    fun urlFile(context: Context, url: String): File? {
        val safe = url.trim()
        if (!(safe.startsWith("http://") || safe.startsWith("https://"))) return null
        val ext = when {
            safe.contains(".jpg", true) || safe.contains(".jpeg", true) -> "jpg"
            safe.contains(".webp", true) -> "webp"
            else -> "png"
        }
        val sha = java.security.MessageDigest.getInstance("SHA-256").digest(safe.toByteArray()).joinToString("") { "%02x".format(it) }
        return File(File(context.cacheDir, "tauri_widget_images"), "$sha.$ext")
    }

    /** A download failure; [kind] is the core's `ImageError` name. */
    class Failure(val kind: String) : Exception(kind)

    /** A declared type that may be an image: none, `image/…` or `application/octet-stream`
     *  (the core sniffs the bytes); anything else (an HTML error page) is not read. */
    fun imageType(contentType: String?): Boolean {
        val t = contentType?.substringBefore(';')?.trim()?.lowercase(Locale.ROOT).orEmpty()
        return t.isEmpty() || t.startsWith("image/") || t == "application/octet-stream"
    }

    /** GET [url] (http/https), at most [maxBytes]. Throws [Failure]. */
    fun download(url: String, maxBytes: Long): ByteArray {
        val safe = url.trim()
        if (!(safe.startsWith("http://") || safe.startsWith("https://"))) throw Failure("invalid-source")
        val conn = try {
            URL(safe).openConnection() as HttpURLConnection
        } catch (e: Exception) {
            throw Failure("invalid-source")
        }
        conn.instanceFollowRedirects = true
        conn.connectTimeout = 8_000
        conn.readTimeout = 10_000
        try {
            conn.connect()
            if (conn.responseCode !in 200..299) throw Failure("fetch-failed")
            if (!imageType(conn.contentType)) throw Failure("not-an-image")
            return conn.inputStream.use { input ->
                val buf = ByteArray(8 * 1024)
                val out = ByteArrayOutputStream()
                var total = 0L
                while (true) {
                    val n = input.read(buf)
                    if (n <= 0) break
                    total += n
                    if (total > maxBytes) throw Failure("too-large")
                    out.write(buf, 0, n)
                }
                out.toByteArray()
            }
        } catch (e: Failure) {
            throw e
        } catch (e: Exception) {
            throw Failure("fetch-failed")
        } finally {
            conn.disconnect()
        }
    }
}
