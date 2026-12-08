package git.s00d.widgets.wear

import git.s00d.widgets.Resolve
import git.s00d.widgets.WidgetStoreKeys
import git.s00d.widgets.text
import org.json.JSONObject

/** One widget placement of one App Group: the widget id and its instance (null: the default). */
data class Placement(val group: String, val widgetId: String, val instance: String?) {
    /** `group|widgetId#instance` (`group|widgetId` for the default). */
    fun key(): String = group + SEP + WidgetStoreKeys.scopedId(widgetId, instance)

    val scopedId: String get() = WidgetStoreKeys.scopedId(widgetId, instance)

    companion object {
        private const val SEP = "|"

        fun parse(key: String): Placement? {
            val i = key.indexOf(SEP)
            if (i <= 0 || i == key.length - 1) return null
            val (w, inst) = WidgetStoreKeys.splitScoped(key.substring(i + 1))
            if (w.isEmpty()) return null
            return Placement(key.substring(0, i), w, inst)
        }
    }
}

/** Every placement of every mirrored group (ADR 0014 §5.1). */
object Placements {
    private const val ACTIVITY_PREFIX = "activity."

    /**
     * Per group (sorted): each widget with a `config:<id>` (default instance first), then the
     * entries of its `instances:<id>` list in list order, then any other `config:<id>#<inst>`
     * (sorted); widgets sorted by id; no `activity.` ids; each placement once.
     */
    fun all(maps: Map<String, Map<String, String>>): List<Placement> = maps.keys.sorted().flatMap { g ->
        val map = maps.getValue(g)
        val byWidget = sortedMapOf<String, LinkedHashSet<String?>>()
        val configs = map.keys.filter { it.startsWith(WidgetStoreKeys.CONFIG_PREFIX) }
            .map { WidgetStoreKeys.splitScoped(it.removePrefix(WidgetStoreKeys.CONFIG_PREFIX)) }
            .filter { (w, _) -> w.isNotEmpty() && !w.startsWith(ACTIVITY_PREFIX) }
        for ((w, inst) in configs) if (inst == null) byWidget.getOrPut(w) { linkedSetOf() }.add(null)
        for (w in configs.map { it.first }.toSortedSet()) {
            val set = byWidget.getOrPut(w) { linkedSetOf() }
            instanceIds(map, w).forEach { set.add(it) }
            configs.filter { it.first == w && it.second != null }.map { it.second }.sortedBy { it }.forEach { set.add(it) }
        }
        byWidget.flatMap { (w, insts) -> insts.map { Placement(g, w, it) } }
    }

    /** Ids of `instances:<widgetId>` in list order. */
    fun instanceIds(map: Map<String, String>, widgetId: String): List<String> =
        WireJson.list(WireJson.arr(map.text(WidgetStoreKeys.INSTANCES_PREFIX + widgetId)))
            .mapNotNull { (it as? JSONObject)?.opt("id") as? String }.filter { it.isNotEmpty() }

    /** The instance's `title` from `instances:<id>`, else `widgetId` (`widgetId · instance` when it has none). */
    fun title(p: Placement, maps: Map<String, Map<String, String>>): String {
        val map = maps[p.group].orEmpty()
        if (p.instance == null) return p.widgetId
        val item = WireJson.list(WireJson.arr(map.text(WidgetStoreKeys.INSTANCES_PREFIX + p.widgetId)))
            .mapNotNull { it as? JSONObject }.firstOrNull { it.optString("id") == p.instance }
        return (item?.opt("title") as? String)?.takeIf { it.isNotEmpty() } ?: "${p.widgetId} · ${p.instance}"
    }

    /** The placement's config text (`config:<id>#<inst>`, else `config:<id>`), decoded (ADR 0015). */
    fun configText(map: Map<String, String>, widgetId: String, instance: String?): String? =
        WidgetStoreKeys.lookupKeys(WidgetStoreKeys.CONFIG_PREFIX, widgetId, instance).firstNotNullOfOrNull { map.text(it) }

    /**
     * A resolve context of the placement over a store snapshot: data = the config's `data`,
     * then `data:<id>`, `data:<id>#<inst>`, then [fetched]; state = the config's `state`, then
     * the stored layers.
     */
    fun context(
        map: Map<String, String>, config: JSONObject, widgetId: String, instance: String?,
        nowMs: Long, locale: String, env: JSONObject, fetched: Any? = null,
    ): Resolve.Context {
        val stored = WidgetStoreKeys.lookupKeys(WidgetStoreKeys.DATA_PREFIX, widgetId, instance).reversed()
            .map { Resolve.json(map.text(it)) }
        val data = Resolve.mergeData(listOf(config.opt("data")) + stored + listOf(fetched))
        val state = WidgetStoreKeys.readState({ map.text(it) }, widgetId, instance, config.opt("state"))
        return Resolve.Context(nowMs, locale, instance, data, state, env)
    }

    /** `{platform: "wearos", family}`. */
    fun env(family: String): JSONObject = JSONObject().put("platform", "wearos").put("family", family)
}
