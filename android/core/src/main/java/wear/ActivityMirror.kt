package git.s00d.widgets.wear

import android.content.SharedPreferences
import git.s00d.widgets.WidgetCodec
import git.s00d.widgets.WireLimits
import org.json.JSONObject

/**
 * The phone's running live activities as the context's top-level `activities` (ADR 0014
 * §5.6): `{id: {group, ts, state}}` from the activity prefs (`active:<id>` → group,
 * `content:<id>` → the expanded content the phone shows, `ts:<id>`); `state` is that content
 * as an envelope (ADR 0015). Pure over the prefs and [running]: the phone's own test of a
 * recorded activity (its notification still shown), so a record a reboot or force-stop left
 * behind does not reach the watch as a live activity.
 */
object ActivityMirror {
    const val PREFS = "__tauri_widget_activities__"

    fun snapshot(prefs: SharedPreferences, running: (String) -> Boolean = { true }): JSONObject? {
        val all = prefs.all
        val out = JSONObject()
        for (key in all.keys.filter { it.startsWith("active:") }.sorted()) {
            val id = key.removePrefix("active:")
            if (!running(id)) continue
            val group = all[key] as? String ?: continue
            val text = WidgetCodec.readable(all["content:$id"] as? String, WireLimits.MAX_INFLATED_BYTES) ?: continue
            if (WireJson.obj(text) == null) continue
            out.put(id, JSONObject().put("group", group).put("ts", (all["ts:$id"] as? Long) ?: 0L).put("state", WidgetCodec.envelope(text)))
        }
        return out.takeIf { it.length() > 0 }
    }

    /** The watch's view of a context's activities, by id: `{group, ts, content}` with `state`
     *  decoded (up to `MAX_INFLATED_BYTES`); malformed or broken entries are skipped. */
    fun read(context: JSONObject): Map<String, JSONObject> {
        val a = context.optJSONObject("activities") ?: return emptyMap()
        return a.keys().asSequence().mapNotNull { id ->
            val e = a.optJSONObject(id) ?: return@mapNotNull null
            val group = e.opt("group") as? String ?: return@mapNotNull null
            if (!WearWire.isAppGroup(group)) return@mapNotNull null
            val content = WidgetCodec.readable(e.opt("state") as? String, WireLimits.MAX_INFLATED_BYTES)
                ?.let(WireJson::obj) ?: return@mapNotNull null
            id to JSONObject().put("group", group).put("ts", e.opt("ts") ?: 0L).put("content", content)
        }.toMap().toSortedMap()
    }
}
