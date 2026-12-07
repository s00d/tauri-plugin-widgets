package git.s00d.widgets.wear

import git.s00d.widgets.Resolve
import git.s00d.widgets.SourceFetch
import git.s00d.widgets.WidgetStoreKeys
import org.json.JSONObject

/** The fields ADR 0014 adds to a group entry of the mirror context (§3.1); a 0013 watch ignores them. */
data class Extras(
    /** ref (`image:asset:<key>`, `image:url:<url>`, `fetched:<scopedId>`) → sha256 hex of the watch bytes. */
    val blobs: Map<String, String> = emptyMap(),
    /** scopedId → ts of the phone's fetched response (`fetched:<scopedId>`). */
    val fetchedTs: Map<String, Long> = emptyMap(),
    /** Secrets revision; null: the phone sends no secrets (opt-in off). */
    val secretsRev: String? = null,
) {
    val isEmpty: Boolean get() = blobs.isEmpty() && fetchedTs.isEmpty() && secretsRev == null
}

/** Pure reading and building of [Extras] (fixture `tests/fixtures/watch/extras.json`). */
object ExtrasWire {
    private const val BLOBS = "blobs"
    private const val FETCHED_TS = "fetchedTs"
    private const val SECRETS_REV = "secretsRev"
    private val SHA = Regex("[0-9a-f]{64}")

    /** A group entry's extras; malformed values are skipped (trust boundary). */
    fun read(groupEntry: JSONObject): Extras {
        val blobs = groupEntry.optJSONObject(BLOBS)?.let { o ->
            o.keys().asSequence().mapNotNull { k -> (o.opt(k) as? String)?.takeIf { SHA.matches(it) }?.let { k to it } }.toMap()
        }.orEmpty()
        val ts = groupEntry.optJSONObject(FETCHED_TS)?.let { o ->
            o.keys().asSequence().mapNotNull { k -> WireJson.seq(o.opt(k))?.let { k to it } }.toMap()
        }.orEmpty()
        val rev = (groupEntry.opt(SECRETS_REV) as? String)?.takeIf { it.isNotEmpty() }
        return Extras(blobs.toSortedMap(), ts.toSortedMap(), rev)
    }

    /** [extras] put into a group entry (empty fields left out, so a group without extras is the 0013 entry). */
    fun write(entry: JSONObject, extras: Extras): JSONObject {
        if (extras.blobs.isNotEmpty()) entry.put(BLOBS, JSONObject(extras.blobs.toSortedMap() as Map<*, *>))
        if (extras.fetchedTs.isNotEmpty()) entry.put(FETCHED_TS, JSONObject(extras.fetchedTs.toSortedMap() as Map<*, *>))
        extras.secretsRev?.let { entry.put(SECRETS_REV, it) }
        return entry
    }

    /** [extras] as stored on the watch (`__mirror_extras__`): the entry fields alone. */
    fun text(extras: Extras): String? = if (extras.isEmpty) null else WireJson.text(write(JSONObject(), extras))

    fun parse(raw: String?): Extras = WireJson.obj(raw)?.let(::read) ?: Extras()

    /**
     * Phone: a group's extras. Image refs of every placement config in [map] (placeholders
     * filled from the placement's data / state); each response in [fetched] (scopedId → the
     * phone's source cache) with a ts as `fetched:<scopedId>`. [blobOf] gives the sha of a
     * ref's watch bytes, or null while it has none (an image still downloading): left out.
     */
    fun build(
        map: Map<String, String>,
        fetched: Map<String, SourceFetch.Cached>,
        blobOf: (ref: String) -> String?,
        secretsRev: String?,
    ): Extras {
        val refs = sortedSetOf<String>()
        for (p in Placements.all(mapOf("" to map))) {
            val (w, inst) = p.widgetId to p.instance
            val config = WireJson.obj(Placements.configText(map, w, inst)) ?: continue
            val ctx = Placements.context(map, config, w, inst, 0, "", Placements.env("small"))
            refs += Blobs.imageRefs(config) { Resolve.interpolate(config, ctx, it) }
        }
        val ts = sortedMapOf<String, Long>()
        for ((scoped, c) in fetched) {
            val t = c.ts ?: continue
            if (c.data == null) continue
            refs += Blobs.FETCHED + scoped
            ts[scoped] = t
        }
        val blobs = sortedMapOf<String, String>()
        for (ref in refs) blobOf(ref)?.let { blobs[ref] = it }
        val keptTs = ts.filterKeys { blobs.containsKey(Blobs.FETCHED + it) }.toSortedMap()
        return Extras(blobs, keptTs, secretsRev)
    }

    /** Watch: distinct shas [extras] references that [have] lacks, sorted. */
    fun wanted(extras: Extras, have: (String) -> Boolean): List<String> =
        extras.blobs.values.toSortedSet().filterNot(have)

    /** Watch: pull the group's secrets when the phone names a revision the watch has not stored. */
    fun needsSecrets(extras: Extras, storedRev: String?): Boolean =
        extras.secretsRev != null && extras.secretsRev != storedRev
}
