package git.s00d.widgets

import android.content.Context
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL

/** The HTTP request of a `source` fetch: the seam tests replace (a fake server). */
fun interface Http {
    /** The response text; null on a non-2xx status or a body over [Resolve.MAX_SOURCE_BYTES]. */
    fun get(req: Resolve.SourceRequest, followRedirects: Boolean): String?
}

/** [Http] over `HttpURLConnection`. */
object UrlHttp : Http {
    private const val TIMEOUT_MS = 8_000

    override fun get(req: Resolve.SourceRequest, followRedirects: Boolean): String? {
        val conn = URL(req.url).openConnection() as HttpURLConnection
        try {
            conn.instanceFollowRedirects = followRedirects
            conn.connectTimeout = TIMEOUT_MS
            conn.readTimeout = TIMEOUT_MS
            conn.requestMethod = req.method
            req.headers.forEach { (k, v) -> conn.setRequestProperty(k, v) }
            if (req.body != null) {
                conn.doOutput = true
                conn.outputStream.use { it.write(req.body.toByteArray()) }
            }
            if (conn.responseCode !in 200..299) return null
            val bytes = conn.inputStream.use { input ->
                val buf = java.io.ByteArrayOutputStream()
                val chunk = ByteArray(8192)
                while (true) {
                    val n = input.read(chunk)
                    if (n < 0) break
                    buf.write(chunk, 0, n)
                    if (buf.size() > Resolve.MAX_SOURCE_BYTES) return null
                }
                buf.toByteArray()
            }
            return String(bytes, Charsets.UTF_8)
        } finally {
            conn.disconnect()
        }
    }
}

/**
 * The `source` cache of a placement and its request (ADR 0008 §5; ADR 0014: the phone and the
 * watch both use it): the response in its own prefs file, never in the shared config map, so a
 * fetch cannot overwrite a newer config the app wrote. Scheduling stays with the host
 * (`WidgetSource` on the phone, `WearSourceWorker` on the watch).
 */
object SourceFetch {
    /** Cached response plus the last failed attempt. */
    data class Cached(val data: Any?, val ts: Long?, val failedAt: Long?) {
        /** Last attempt, ok or failed: failures back off by `refreshMinutes` too (no retry storm). */
        val attempt: Long? get() = listOfNotNull(ts, failedAt).maxOrNull()
    }

    fun isDue(attempt: Long?, now: Long, refreshMinutes: Int): Boolean =
        attempt == null || now - attempt >= refreshMinutes * 60_000L

    /** The request context: `{{locale}}`, `{{instance}}`, `{{env.platform}}`
     *  (the worker has no size, so no `env.family`). */
    fun requestContext(context: Context, instance: String?, platform: String = "android"): Resolve.Context {
        val locale = currentLocaleTag(context)
        val env = JSONObject().put("platform", platform)
        return Resolve.Context(System.currentTimeMillis(), locale, instance, env = env)
    }

    /** Minimum time between two refresh taps that fetch (ADR 0008 §5). */
    const val REFRESH_THROTTLE_MS = 60_000L

    /** Rust `secrets::names_secret`: a `{{secret.NAME}}` token in a `source.headers` value. */
    fun namesSecret(config: JSONObject, name: String): Boolean {
        val headers = config.optJSONObject("source")?.optJSONObject("headers") ?: return false
        return headers.keys().asSequence().mapNotNull { headers.opt(it) as? String }.any { value ->
            var rest = value
            while (true) {
                val open = rest.indexOf("{{secret.")
                if (open < 0) break
                val after = rest.substring(open + "{{secret.".length)
                val close = after.indexOf("}}")
                if (close < 0) break
                if (after.substring(0, close).trim() == name) return@any true
                rest = after.substring(close + 2)
            }
            false
        }
    }

    /** Drop the response's time and failure stamp (the response stays) unless [throttle]
     *  and an attempt is younger than [REFRESH_THROTTLE_MS]. */
    @Synchronized
    fun markStale(context: Context, scopedId: String, now: Long, throttle: Boolean = true): Boolean {
        val p = prefs(context)
        val obj = p.getString(scopedId, null)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
        val last = listOf("ts", "failedAt", "attempt").filter(obj::has).maxOfOrNull(obj::optLong)
        if (throttle && last != null && now - last < REFRESH_THROTTLE_MS) return false
        obj.remove("ts")
        obj.remove("failedAt")
        p.edit().putString(scopedId, obj.toString()).commit()
        return true
    }

    /** A fetch starts (the refresh throttle counts from it). */
    @Synchronized
    fun stampAttempt(context: Context, scopedId: String, at: Long) = update(context, scopedId) { it.put("attempt", at) }

    /** Why the last fetch sent nothing or failed (`secret-missing`, `fetch-failed`); null
     *  after a response. */
    fun error(context: Context, scopedId: String): String? =
        prefs(context).getString(scopedId, null)?.let { runCatching { JSONObject(it) }.getOrNull() }
            ?.optString("error")?.takeIf { it.isNotEmpty() }

    @Synchronized
    fun recordError(context: Context, scopedId: String, error: String) = update(context, scopedId) { it.put("error", error) }

    private fun update(context: Context, scopedId: String, change: (JSONObject) -> Unit) {
        val p = prefs(context)
        val obj = p.getString(scopedId, null)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
        change(obj)
        p.edit().putString(scopedId, obj.toString()).commit()
    }

    /** [followRedirects] false for a request carrying a secret: a 3xx is a failed fetch,
     *  so the header is never replayed to another host. */
    fun get(req: Resolve.SourceRequest, followRedirects: Boolean = true, http: Http = UrlHttp): String? =
        http.get(req, followRedirects)

    fun read(context: Context, scopedId: String): Cached {
        val raw = prefs(context).getString(scopedId, null) ?: return Cached(null, null, null)
        val obj = runCatching { JSONObject(raw) }.getOrNull() ?: return Cached(null, null, null)
        return Cached(
            Resolve.json(obj.optString("raw")),
            if (obj.has("ts")) obj.optLong("ts") else null,
            if (obj.has("failedAt")) obj.optLong("failedAt") else null,
        )
    }

    /** The cached response text as fetched (the Wear OS `fetched:` blob); null when none. */
    fun raw(context: Context, scopedId: String): String? =
        prefs(context).getString(scopedId, null)?.let { runCatching { JSONObject(it) }.getOrNull() }
            ?.takeIf { it.has("raw") }?.optString("raw")

    fun write(context: Context, scopedId: String, text: String, ts: Long) {
        prefs(context).edit().putString(scopedId, JSONObject().put("raw", text).put("ts", ts).toString()).apply()
    }

    /** Keep the last good response; only stamp the failure. */
    fun recordFailure(context: Context, scopedId: String, at: Long) {
        val p = prefs(context)
        val obj = p.getString(scopedId, null)?.let { runCatching { JSONObject(it) }.getOrNull() } ?: JSONObject()
        p.edit().putString(scopedId, obj.put("failedAt", at).toString()).apply()
    }

    /** Every placement with a cache entry, sorted. */
    fun scopedIds(context: Context): List<String> = prefs(context).all.keys.sorted()

    private fun prefs(context: Context) =
        context.getSharedPreferences(WidgetStoreKeys.FETCHED_PREFS, Context.MODE_PRIVATE)
}
