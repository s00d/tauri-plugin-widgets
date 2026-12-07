package git.s00d.widgets.wear

import git.s00d.widgets.Secrets
import git.s00d.widgets.WidgetStoreKeys
import org.json.JSONArray
import org.json.JSONObject

/**
 * The secrets pull (ADR 0014 §6.3): the watch asks with `{v, epoch, group, rev}`, the phone
 * answers `{v, epoch, group, rev, hosts, values}`, only with the names the group's mirrored
 * configs send to a host `secretHosts` lists. Pure.
 */
object SecretsWire {
    data class Parsed(val rev: String, val hosts: List<String>, val values: Map<String, String>)
    data class Request(val epoch: String, val group: String, val rev: String)

    /**
     * Phone: the names a `source` header of a config in [map] fills with `{{secret.NAME}}`, only
     * where the request's host is in [hosts] (what `Secrets.request` would look up), for every
     * placement config (`{{instance}}` in the url filled).
     */
    fun namesFor(map: Map<String, String>, hosts: List<String>): Set<String> {
        val names = sortedSetOf<String>()
        for (p in Placements.all(mapOf("" to map))) {
            val (w, inst) = p.widgetId to p.instance
            val config = WireJson.obj(Placements.configText(map, w, inst)) ?: continue
            if (config.optJSONObject("source") == null) continue
            val ctx = Placements.context(map, config, w, inst, 0, "", Placements.env("small"))
            Secrets.request(config, ctx, hosts) { name -> names.add(name); "" }
        }
        return names
    }

    /**
     * The group's revision on the wire: the phone's secrets revision ([base], moved by every
     * secret change), the names a reply holds ([names], moved by a config that starts or stops
     * naming one; without them a secret stored before the config naming it never reached the
     * watch, wear-e2e S12) and the reply's [hosts] (a delisted host moves it, so the watch
     * stops sending the secret there). Lines: base, names sorted, "", hosts sorted (`extras.json`).
     */
    fun rev(base: String, names: Set<String>, hosts: List<String>): String =
        Blobs.sha256((listOf(base) + names.sorted() + "" + hosts.sorted()).joinToString("\n").toByteArray()).take(16)

    fun request(epoch: String, group: String, rev: String): ByteArray =
        WireJson.text(JSONObject().put("v", WearWire.VERSION).put("epoch", epoch).put("group", group).put("rev", rev))
            .toByteArray()

    /** Phone: a watch request; null when foreign (version, group). */
    fun parseRequest(bytes: ByteArray): Request? {
        val o = WireJson.obj(String(bytes)) ?: return null
        if (WireJson.seq(o.opt("v")) != WearWire.VERSION.toLong()) return null
        val epoch = o.opt("epoch") as? String ?: return null
        val group = o.opt("group") as? String ?: return null
        val rev = o.opt("rev") as? String ?: return null
        if (!WearWire.isAppGroup(group)) return null
        return Request(epoch, group, rev)
    }

    fun reply(epoch: String, group: String, rev: String, hosts: List<String>, values: Map<String, String>): JSONObject =
        JSONObject().put("v", WearWire.VERSION).put("epoch", epoch).put("group", group).put("rev", rev)
            .put("hosts", JSONArray(hosts)).put("values", JSONObject(values.toSortedMap() as Map<*, *>))

    /** Watch: a reply for [group] under the mirror [epoch]; null when foreign or malformed. */
    fun parse(bytes: ByteArray, epoch: String, group: String): Parsed? {
        val o = WireJson.obj(String(bytes)) ?: return null
        if (WireJson.seq(o.opt("v")) != WearWire.VERSION.toLong()) return null
        if (o.opt("epoch") != epoch || o.opt("group") != group) return null
        val rev = (o.opt("rev") as? String)?.takeIf { it.isNotEmpty() } ?: return null
        val hosts = WireJson.list(o.optJSONArray("hosts") ?: return null).map { it as? String ?: return null }
        val v = o.optJSONObject("values") ?: return null
        val values = v.keys().asSequence().associateWith { k -> v.opt(k) as? String ?: return null }
        if (!values.keys.all(Secrets::validName)) return null
        return Parsed(rev, hosts, values)
    }
}
