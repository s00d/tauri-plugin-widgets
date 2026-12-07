package git.s00d.widgets.wear

import git.s00d.widgets.El
import git.s00d.widgets.Resolve
import git.s00d.widgets.layoutFor
import org.json.JSONObject

/**
 * The watch surfaces' shared pipeline (ADR 0014 §5): a placement's config over the replica →
 * `Resolve` with env `{platform: "wearos", family}` → `layoutFor(family)` → [El], the input of
 * [ProtoLayoutRender] (tile, app screen) and of the complication map.
 */
object WearSurfaces {
    fun env(family: String): JSONObject = Placements.env(family)

    /** The resolved layout of [p] for [family], or null (no config / no layout for it). */
    fun layout(
        maps: Map<String, Map<String, String>>,
        fetched: Any?,
        p: Placement,
        family: String,
        nowMs: Long,
        locale: String,
    ): El? {
        val map = maps[p.group] ?: return null
        val config = Resolve.json(Placements.configText(map, p.widgetId, p.instance)) as? JSONObject ?: return null
        val ctx = Placements.context(map, config, p.widgetId, p.instance, nowMs, locale, env(family), fetched)
        val resolved = Resolve.resolve(config, ctx)
        return layoutFor(resolved, family)?.let(::El)
    }
}
