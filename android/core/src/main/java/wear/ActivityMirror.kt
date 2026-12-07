package git.s00d.widgets.wear

import android.content.SharedPreferences
import org.json.JSONObject

/**
 * The phone's running live activities as the context's top-level `activities` (ADR 0014
 * §5.6): `{id: {group, ts, content}}` from the activity prefs (`active:<id>` → group,
 * `content:<id>` → the expanded content the phone shows, `ts:<id>`). Pure over the prefs.
 */
object ActivityMirror {
    const val PREFS = "__tauri_widget_activities__"

    fun snapshot(prefs: SharedPreferences): JSONObject? {
        val all = prefs.all
        val out = JSONObject()
        for (key in all.keys.filter { it.startsWith("active:") }.sorted()) {
            val id = key.removePrefix("active:")
            val group = all[key] as? String ?: continue
            val content = WireJson.obj(all["content:$id"] as? String) ?: continue
            out.put(id, JSONObject().put("group", group).put("ts", (all["ts:$id"] as? Long) ?: 0L).put("content", content))
        }
        return out.takeIf { it.length() > 0 }
    }

    /** The watch's view of a context's activities, by id; malformed entries are skipped. */
    fun read(context: JSONObject): Map<String, JSONObject> {
        val a = context.optJSONObject("activities") ?: return emptyMap()
        return a.keys().asSequence().mapNotNull { id ->
            val e = a.optJSONObject(id) ?: return@mapNotNull null
            val group = e.opt("group") as? String ?: return@mapNotNull null
            if (!WearWire.isAppGroup(group) || e.optJSONObject("content") == null) return@mapNotNull null
            id to e
        }.toMap().toSortedMap()
    }
}
