package git.s00d.widgets.wear

import org.json.JSONArray
import org.json.JSONObject

/** JSON as the wire writes it: object keys sorted (Swift `.sortedKeys`), so equal values give equal bytes. */
object WireJson {
    fun text(v: Any?): String = StringBuilder().also { write(it, v) }.toString()

    private fun write(out: StringBuilder, v: Any?) {
        when (v) {
            null, JSONObject.NULL -> out.append("null")
            is JSONObject -> {
                out.append('{')
                v.keys().asSequence().sorted().forEachIndexed { i, k ->
                    if (i > 0) out.append(',')
                    out.append(JSONObject.quote(k)).append(':')
                    write(out, v.opt(k))
                }
                out.append('}')
            }
            is Map<*, *> -> write(out, JSONObject(v.mapKeys { it.key.toString() }))
            is JSONArray -> {
                out.append('[')
                for (i in 0 until v.length()) {
                    if (i > 0) out.append(',')
                    write(out, v.opt(i))
                }
                out.append(']')
            }
            is Collection<*> -> write(out, JSONArray(v))
            is String -> out.append(JSONObject.quote(v))
            is Boolean -> out.append(v)
            is Number -> out.append(JSONObject.numberToString(v))
            else -> out.append(JSONObject.quote(v.toString()))
        }
    }

    /** Parsed JSON object, or null. */
    fun obj(raw: String?): JSONObject? = raw?.let { runCatching { JSONObject(it) }.getOrNull() }

    /** Parsed JSON array, or null. */
    fun arr(raw: String?): JSONArray? = raw?.let { runCatching { JSONArray(it) }.getOrNull() }

    /** A whole non-negative number below 2^63 (`NSNumber.uint64Value` of the Swift ports),
     *  else null: an infinite or larger double would clamp to Long.MAX_VALUE. */
    fun seq(v: Any?): Long? = when (v) {
        is Int -> v.toLong().takeIf { it >= 0 }
        is Long -> v.takeIf { it >= 0 }
        is Number -> v.toDouble().takeIf { it >= 0 && it == Math.rint(it) && it < TWO_63 }?.toLong()
        else -> null
    }

    private const val TWO_63 = 9.223372036854775807E18

    fun list(a: JSONArray?): List<Any?> = if (a == null) emptyList() else (0 until a.length()).map { a.opt(it) }
}
