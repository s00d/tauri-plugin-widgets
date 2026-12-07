package git.s00d.widgets.wear

import org.json.JSONObject

/**
 * A tap as a string (ADR 0014 §5.2, §5.3): the ProtoLayout clickable id of a tile element and
 * the path of a complication's `tauri-wear://tap/…` data URI. `t1:` + compact JSON
 * `{g, w, i?, a?, p?, s?}`: group, widget id, instance, and the element's `action`, `payload`,
 * `set` as drawn (unfilled; the watch fills them against its replica when the tap runs).
 * A tile's ids also carry `f`, the frame they were drawn in: each drawn clickable is unique, so
 * a request repeating the last clicked id is told apart from a new click of the same element.
 */
object WearTap {
    private const val PREFIX = "t1:"
    private val FIELDS = listOf("action" to "a", "payload" to "p", "set" to "s")

    fun encode(p: Placement, fields: JSONObject, frame: Long? = null): String {
        val o = JSONObject().put("g", p.group).put("w", p.widgetId)
        p.instance?.let { o.put("i", it) }
        frame?.let { o.put("f", it) }
        for ((long, short) in FIELDS) fields.opt(long)?.takeIf { it != JSONObject.NULL }?.let { o.put(short, it) }
        return PREFIX + WireJson.text(o)
    }

    /** The placement and `{action?, payload?, set?}`; null for anything else (a foreign id). */
    fun decode(id: String): Pair<Placement, JSONObject>? {
        if (!id.startsWith(PREFIX)) return null
        val o = WireJson.obj(id.substring(PREFIX.length)) ?: return null
        val g = o.opt("g") as? String ?: return null
        val w = o.opt("w") as? String ?: return null
        if (!WearWire.isAppGroup(g) || w.isEmpty()) return null
        val inst = (o.opt("i") as? String)?.takeIf { it.isNotEmpty() }
        val tap = JSONObject()
        for ((long, short) in FIELDS) if (o.has(short)) tap.put(long, o.opt(short))
        if (tap.has("set") && tap.opt("set") !is JSONObject) return null
        return Placement(g, w, inst) to tap
    }
}
