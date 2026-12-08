package git.s00d.widgets.wear

import org.json.JSONArray
import org.json.JSONObject
import java.security.MessageDigest

/** Content-addressed payloads a watch needs (ADR 0014 §3.1, §7): their refs and digests. */
object Blobs {
    const val IMAGE_ASSET = "image:asset:"
    const val IMAGE_URL = "image:url:"
    const val FETCHED = "fetched:"

    /**
     * `image:asset:<key>` / `image:url:<url>` of every `image` element anywhere in [config]
     * (layouts, entries, templates, fallback) and of the complication `icon`. A value with
     * `{{…}}` goes through [fill] (the placement's data / state); one still holding `{{` after it
     * is no ref. `data` images travel inside the config; `systemName` is drawn on the watch.
     */
    fun imageRefs(config: JSONObject, fill: (String) -> String = { it }): Set<String> {
        val out = sortedSetOf<String>()
        fun source(o: JSONObject) {
            for ((field, prefix) in listOf("asset" to IMAGE_ASSET, "url" to IMAGE_URL)) {
                val raw = o.opt(field) as? String ?: continue
                val v = if (raw.contains("{{")) fill(raw) else raw
                if (v.isNotEmpty() && !v.contains("{{")) out.add(prefix + v)
            }
        }
        fun walk(v: Any?) {
            when (v) {
                is JSONObject -> {
                    if (v.opt("type") == "image") source(v)
                    v.keys().forEach { walk(v.opt(it)) }
                }
                is JSONArray -> for (i in 0 until v.length()) walk(v.opt(i))
            }
        }
        walk(config)
        config.optJSONObject("complication")?.optJSONObject("icon")?.let(::source)
        return out
    }

    /** Lowercase hex SHA-256. */
    fun sha256(bytes: ByteArray): String =
        MessageDigest.getInstance("SHA-256").digest(bytes).joinToString("") { "%02x".format(it) }
}
