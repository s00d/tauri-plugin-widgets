package git.s00d.widgets.wear

import android.content.SharedPreferences
import git.s00d.widgets.SourceFetch
import git.s00d.widgets.WidgetStoreKeys
import git.s00d.widgets.WireLimits
import git.s00d.widgets.text
import git.s00d.widgets.encodeForWatch
import org.json.JSONObject
import java.util.concurrent.Executor
import java.util.concurrent.Future
import java.util.concurrent.FutureTask

/** The phone's secrets as the mirror sees them; one implementation over core `Secrets`, a map in tests. */
interface SecretsSource {
    /** `plugins.widgets.watchSecrets` as the plugin last persisted it (default false). */
    fun enabled(): Boolean
    fun hosts(): List<String>
    fun get(group: String, name: String): String?
    /** Random id rotated by every secret / `secretHosts` change of [group]; null before the first. */
    fun rev(group: String): String?
}

/**
 * Watch bytes of a blob ref (ADR 0014 §7): an image downscaled and re-encoded once per source
 * bytes ([encodeForWatch]), a fetched response as is. Used only on the [PhoneMirror] executor.
 */
class PhoneBlobs(private val read: (ref: String, group: String) -> ByteArray?) {
    private val memo = HashMap<String, Pair<String, String>>()
    private val bytesBySha = HashMap<String, ByteArray>()

    fun shaOf(ref: String, group: String): String? {
        val src = read(ref, group) ?: return null
        val srcSha = Blobs.sha256(src)
        val key = "$group\n$ref"
        memo[key]?.takeIf { it.first == srcSha && it.second in bytesBySha }?.let { return it.second }
        val watch = if (ref.startsWith(Blobs.FETCHED)) src else encodeForWatch(src) ?: return null
        val sha = Blobs.sha256(watch)
        bytesBySha[sha] = watch
        memo[key] = srcSha to sha
        return sha
    }

    fun bytes(sha: String): ByteArray? = bytesBySha[sha]

    /** Forget the bytes of every sha not in [shas]. */
    fun retain(shas: Set<String>) {
        bytesBySha.keys.retainAll(shas)
        memo.values.removeAll { it.second !in shas }
    }
}

/**
 * The phone end of the Wear OS mirror (ADR 0014 §2–§3). Owns the last digest, the blob items
 * put, the last error; touched only on [executor] (`lastError` is also read by [status]).
 * Puts one context for every App Group of the registry, applies each watch outbox exactly
 * once, answers outbox and secrets requests.
 */
class PhoneMirror(
    private val link: WearLink,
    private val prefs: (group: String) -> SharedPreferences,
    private val groups: () -> List<String>,
    private val sources: (group: String) -> Map<String, SourceFetch.Cached>,
    private val blobs: PhoneBlobs,
    private val secrets: SecretsSource,
    private val activities: () -> JSONObject?,
    private val executor: Executor,
    private val now: () -> Long = System::currentTimeMillis,
    private val notify: (group: String) -> Unit = { WearHooks.pendingActions?.invoke(it) },
    private val log: (String) -> Unit = { android.util.Log.i(TAG, it) },
) {
    private var lastDigest: String? = null
    private var putBlobs: MutableSet<String>? = null
    @Volatile private var lastError: String? = null

    private fun <T> submit(work: () -> T): Future<T> = FutureTask(work).also(executor::execute)

    /** After any store, cache or registry change: put the context when it changed. */
    fun mirror(): Future<*> = submit { send(force = false) }

    /** Outbox items (watch → phone). */
    fun receive(items: List<WearItem>): Future<*> = submit {
        var force = false
        for (item in items.filter { it.path == WearWire.PATH_OUTBOX }) {
            val ctx = contextOf(item) ?: continue
            force = applyOutboxes(ctx, "item") || force
        }
        send(force)
    }

    /** A watch request: an outbox (reply: the context after the write) or a secrets pull. */
    fun answer(path: String, bytes: ByteArray): Future<ByteArray> = submit {
        when (path) {
            WearWire.PATH_OUTBOX -> {
                WireJson.obj(String(bytes))?.let { applyOutboxes(it, "request") }
                send(force = false)
                WireJson.text(build().first).toByteArray()
            }
            WearWire.PATH_SECRETS -> secretsReply(bytes)
            else -> ByteArray(0)
        }
    }

    /** Process start: the outboxes waiting as items, the blob items already put, then the context. */
    fun start(): Future<*> = submit {
        loadPutBlobs()
        var force = false
        for (item in link.items(WearWire.PATH_OUTBOX)) contextOf(item)?.let { force = applyOutboxes(it, "item") || force }
        send(force)
    }

    /** `getWatchStatus`: `{supported, paired, watchAppInstalled, mirroring, lastError}`. */
    fun status(): JSONObject {
        val paired = runCatching { link.connected().isNotEmpty() }.getOrDefault(false)
        val installed = runCatching { link.nodes(WearWire.CAP_WATCH).isNotEmpty() }.getOrDefault(false)
        return JSONObject().put("supported", true).put("paired", paired).put("watchAppInstalled", installed)
            .put("mirroring", installed && lastError == null).put("lastError", lastError ?: JSONObject.NULL)
    }

    private fun snapshot(p: SharedPreferences): Map<String, String> =
        p.all.mapNotNull { (k, v) -> (v as? String)?.let { k to it } }.toMap()

    private fun contextOf(item: WearItem): JSONObject? {
        val bytes = item.bytes ?: item.assets["ca"]?.let { link.asset(item, "ca") } ?: return null
        return WireJson.obj(String(bytes))
    }

    /** Each outbox under the store lock; true when one needs our context again (`needsResend`). */
    private fun applyOutboxes(context: JSONObject, via: String): Boolean {
        var resend = false
        for (box in WearWire.outboxes(context)) {
            var applied = false
            var epoch: String? = null
            var done = 0L
            WidgetStoreKeys.updateLocked(prefs(box.group)) { m ->
                val made = WearWire.ensureEpoch(m)
                done = WearWire.applied(m)[box.id] ?: 0L
                applied = WearWire.apply(box, m, now())
                epoch = m.text(WearWire.EPOCH)
                made || applied
            }
            val newest = (box.envelopes.optJSONObject(box.envelopes.length() - 1)?.opt("ts") as? Number)?.toLong()
            val age = if (applied && newest != null) (now() - newest).toString() else "-"
            log("outbox received group=${box.group} id=${box.id} peer=${box.peer ?: "-"} seqStart=${box.seqStart} count=${box.envelopes.length()} applied=$applied via=$via age=$age")
            if (applied) notify(box.group)
            if (via == "item" && WearWire.needsResend(box, applied, epoch, done)) resend = true
        }
        return resend
    }

    /** The context and its extras; groups without an epoch get one first. */
    private fun build(): Pair<JSONObject, Map<String, Extras>> {
        val gs = groups().filter(WearWire::isAppGroup).sorted()
        val maps = gs.associateWith { g ->
            val p = prefs(g)
            if (WidgetStoreKeys.read(p, WearWire.EPOCH).isNullOrEmpty()) WidgetStoreKeys.updateLocked(p) { WearWire.ensureEpoch(it) }
            snapshot(p)
        }
        val on = secrets.enabled()
        val hosts = if (on) secrets.hosts() else emptyList()
        val extras = maps.mapValues { (g, m) ->
            // Only the responses of this group's placements (the source cache is app-wide).
            val placed = Placements.all(mapOf(g to m)).map { it.scopedId }.toSet()
            ExtrasWire.build(m, sources(g).filterKeys { it in placed }, { blobs.shaOf(it, g) }, if (on) secretsRev(g, m, hosts) else null)
        }
        return WearWire.context(maps, extras, activities()) to extras
    }

    private fun send(force: Boolean) {
        val (ctx, extras) = build()
        if (ctx.getJSONObject("groups").length() == 0) return
        val digest = WearWire.digest(ctx)
        if (!force && digest == lastDigest) return
        if (force) ctx.put("resent", now())
        val bytes = WireJson.text(ctx).toByteArray()
        if (bytes.size > WireLimits.WATCH_CONTEXT_MAX_BYTES) {
            lastError = "payloadTooLarge"
            log("context not sent: ${bytes.size} bytes > ${WireLimits.WATCH_CONTEXT_MAX_BYTES} (payloadTooLarge)")
            return
        }
        try {
            loadPutBlobs()
            val put = putBlobs!!
            val referenced = extras.values.flatMap { it.blobs.values }.toSet()
            for (sha in (referenced - put).sorted()) {
                val b = blobs.bytes(sha) ?: continue
                link.put(WearWire.PATH_BLOB + sha, null, mapOf("b" to b))
                put += sha
                log("blob put sha=$sha bytes=${b.size}")
            }
            if (bytes.size <= WearWire.INLINE_MAX) link.put(WearWire.PATH_MIRROR, bytes)
            else link.put(WearWire.PATH_MIRROR, null, mapOf("ca" to bytes))
            for (sha in (put - referenced).sorted()) {
                link.delete(WearWire.PATH_BLOB + sha)
                put -= sha
                log("blob deleted sha=$sha")
            }
            blobs.retain(referenced)
            lastDigest = digest
            lastError = null
            val g = ctx.getJSONObject("groups")
            val epochs = g.keys().asSequence().sorted().joinToString(",") { "$it:${g.getJSONObject(it).optString("epoch")}" }
            log("context sent groups=${g.length()} epoch=$epochs bytes=${bytes.size} asset=${bytes.size > WearWire.INLINE_MAX} force=$force")
        } catch (e: WearLinkError) {
            lastError = e.kind
            log("context send failed: ${e.kind} ${e.message}")
        }
    }

    private fun loadPutBlobs() {
        if (putBlobs != null) return
        putBlobs = runCatching { link.items(WearWire.PATH_BLOB) }.getOrDefault(emptyList())
            .map { it.path.removePrefix(WearWire.PATH_BLOB) }.toMutableSet()
    }

    /** The context's and the reply's `secretsRev` of [g] (null before its first secret). */
    private fun secretsRev(g: String, map: Map<String, String>, hosts: List<String>): String? =
        secrets.rev(g)?.let { SecretsWire.rev(it, SecretsWire.namesFor(map, hosts), hosts) }

    private fun secretsReply(bytes: ByteArray): ByteArray {
        val req = SecretsWire.parseRequest(bytes) ?: return ByteArray(0)
        val map = snapshot(prefs(req.group))
        val epoch = map.text(WearWire.EPOCH).orEmpty()
        val reply = if (!secrets.enabled()) {
            SecretsWire.reply(epoch, req.group, OFF, emptyList(), emptyMap())
        } else {
            val hosts = secrets.hosts()
            val values = SecretsWire.namesFor(map, hosts).mapNotNull { n -> secrets.get(req.group, n)?.let { n to it } }.toMap()
            SecretsWire.reply(epoch, req.group, secretsRev(req.group, map, hosts) ?: OFF, hosts, values)
        }
        log("secrets answered group=${req.group} names=${reply.getJSONObject("values").length()} enabled=${secrets.enabled()}")
        return WireJson.text(reply).toByteArray()
    }

    companion object {
        const val TAG = "TauriWear"
        /** Revision of an answer while the opt-in is off: the watch stores nothing under it. */
        const val OFF = "off"
    }
}
