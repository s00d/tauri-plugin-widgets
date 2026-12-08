package git.s00d.widgets.wear

import android.content.Context
import git.s00d.widgets.Http
import git.s00d.widgets.Resolve
import git.s00d.widgets.Secrets
import git.s00d.widgets.SourceFetch
import git.s00d.widgets.WidgetStoreKeys
import git.s00d.widgets.text
import org.json.JSONObject

/**
 * The watch's own `source` fetch (ADR 0014 §6.1), the rule both watches follow: a placement
 * draws the freshest of its watch cache and the phone's mirrored response (`fetched:` blob with
 * `fetchedTs`); it is due when that is older than `refreshMinutes` or than the mirrored
 * `source-due:` stamp. The request runs on the watch with the watch's own secrets
 * (`WearSourceWorker`), never inside a render. The watch cache is keyed per group
 * ([cacheKey]): every group of every app is mirrored.
 */
object WatchSource {
    const val PLATFORM = "wearos"

    fun cacheKey(p: Placement): String = p.group + "|" + p.scopedId

    private fun config(p: Placement, map: Map<String, String>): JSONObject? =
        Resolve.json(Placements.configText(map, p.widgetId, p.instance)) as? JSONObject

    /** The phone's response of [p] and its ts, when both the ts and the bytes are here. */
    private fun mirrored(p: Placement, map: Map<String, String>, blob: (String) -> ByteArray?): Pair<Any?, Long>? {
        val extras = WearWire.storedExtras(map)
        val ts = extras.fetchedTs[p.scopedId] ?: return null
        val sha = extras.blobs[Blobs.FETCHED + p.scopedId] ?: return null
        val bytes = blob(sha) ?: return null
        return Resolve.json(String(bytes)) to ts
    }

    /** The data [p] draws and its ts: the freshest of the watch cache and the phone's response. */
    fun data(ctx: Context, p: Placement, map: Map<String, String>, blob: (String) -> ByteArray?): Pair<Any?, Long?> {
        val own = SourceFetch.read(ctx, cacheKey(p))
        val phone = mirrored(p, map, blob)
        return if (phone != null && (own.ts == null || phone.second > own.ts)) phone else own.data to own.ts
    }

    /** Whether [p] has a source to fetch now (the last attempt on either side vs its minutes and `source-due:`). */
    fun due(ctx: Context, p: Placement, map: Map<String, String>, now: Long): Boolean {
        val config = config(p, map) ?: return false
        val req = Resolve.sourceRequest(config, SourceFetch.requestContext(ctx, p.instance, PLATFORM)) ?: return false
        val phoneTs = WearWire.storedExtras(map).fetchedTs[p.scopedId]
        val last = listOfNotNull(SourceFetch.read(ctx, cacheKey(p)).attempt, phoneTs).maxOrNull() ?: return true
        val dueAfter = WidgetStoreKeys.lookupKeys("source-due:", p.widgetId, p.instance)
            .firstNotNullOfOrNull { map.text(it)?.toLongOrNull() }
        if (dueAfter != null && last < dueAfter) return true
        return SourceFetch.isDue(last, now, req.refreshMinutes)
    }

    /**
     * The watch stored new values of [names] for [group] (the phone's `WidgetSource.secretChanged`):
     * every placement of [map] whose source header names one drops its own response time and
     * failure stamp, so it is due at once (a `secret-missing` failure backs off by its minutes
     * otherwise; wear-e2e S12). Returns those placements.
     */
    fun secretsChanged(ctx: Context, group: String, map: Map<String, String>, names: Set<String>, now: Long): List<Placement> =
        Placements.all(mapOf(group to map)).filter { p ->
            val c = config(p, map) ?: return@filter false
            names.any { SourceFetch.namesSecret(c, it) }
        }.onEach { SourceFetch.markStale(ctx, cacheKey(it), now, throttle = false) }

    /** Every placement of [maps] whose source is due. */
    fun duePlacements(ctx: Context, maps: Map<String, Map<String, String>>, now: Long): List<Placement> =
        Placements.all(maps).filter { due(ctx, it, maps.getValue(it.group), now) }

    /**
     * One request for [p]: `ok`, `no-source`, `secret-missing`, `secret-host-not-allowed` or
     * `fetch-failed`. A secret header goes only to a host of the stored `secretHosts`, and
     * such a request follows no redirect. A failure keeps the cache; only the [final] attempt
     * records it (so the backoff counts from it).
     */
    fun fetch(ctx: Context, p: Placement, map: Map<String, String>, http: Http, now: Long, final: Boolean): String {
        val key = cacheKey(p)
        val config = config(p, map) ?: return "no-source"
        val filled = Secrets.request(config, SourceFetch.requestContext(ctx, p.instance, PLATFORM), Secrets.mirroredHosts(ctx)) {
            Secrets.get(ctx, p.group, it)
        }
        val req = when (filled) {
            is Secrets.Filled.Request -> filled
            Secrets.Filled.SecretMissing, Secrets.Filled.SecretHostNotAllowed -> {
                val kind = if (filled == Secrets.Filled.SecretMissing) "secret-missing" else "secret-host-not-allowed"
                SourceFetch.recordError(ctx, key, kind)
                SourceFetch.recordFailure(ctx, key, now)
                return kind
            }
            else -> return "no-source"
        }
        SourceFetch.stampAttempt(ctx, key, now)
        val text = runCatching { SourceFetch.get(req.request, followRedirects = !req.withSecret, http = http) }.getOrNull()
        if (text == null || Resolve.json(text) == null) {
            if (final) {
                SourceFetch.recordError(ctx, key, "fetch-failed")
                SourceFetch.recordFailure(ctx, key, now)
            }
            return "fetch-failed"
        }
        SourceFetch.write(ctx, key, text, now)
        return "ok"
    }
}
