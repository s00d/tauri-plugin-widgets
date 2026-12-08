package git.s00d.widgets.wear

import android.content.SharedPreferences
import git.s00d.widgets.WidgetStoreKeys
import org.json.JSONArray
import org.json.JSONObject
import java.io.File
import java.util.UUID
import java.util.concurrent.Executor
import java.util.concurrent.Future
import java.util.concurrent.FutureTask

/** The watch's own secrets store (core `Secrets` on the watch; a map in tests). */
interface WatchSecrets {
    fun get(group: String, name: String): String?
    fun hosts(group: String): List<String>
    /** [values] become the group's whole set (names not in it are deleted). */
    fun replace(group: String, values: Map<String, String>, hosts: List<String>)
    fun clear(group: String)
}

/**
 * The watch end of the Wear OS mirror (ADR 0014 §2–§3). Owns the applied extras / activities
 * bookkeeping, the blob cache, the stored secrets revision and the surface selections
 * (watch meta prefs, under `STORE_LOCK`); group stores are transformed only by [WearWire]
 * inside `updateLocked`. Network work runs on [executor]; [tap] writes the replica at once.
 * [installDir] (`noBackupFilesDir`: never backed up) holds each group's outbox id: an outbox
 * restored by Auto Backup carries an older id and seq the phone already applied past, so one
 * this install did not make is replaced by a new outbox (new id) before any tap joins it.
 */
class WatchMirror(
    private val link: WearLink,
    private val prefs: (group: String) -> SharedPreferences,
    private val meta: SharedPreferences,
    private val blobs: BlobStore,
    private val installDir: File,
    private val secrets: WatchSecrets,
    private val surfaces: Surfaces,
    private val executor: Executor,
    private val now: () -> Long = System::currentTimeMillis,
    private val newId: () -> String = { UUID.randomUUID().toString().uppercase() },
    private val log: (String) -> Unit = { android.util.Log.i(PhoneMirror.TAG, it) },
) {
    interface Surfaces {
        fun redraw(groups: Set<String>)
        fun activities(snapshot: Map<String, JSONObject>)
        /** The watch stored new values of [names]: the sources naming them refetch now. */
        fun secretsChanged(group: String, names: Set<String>)
    }

    @Volatile private var lastError: String? = null
    @Volatile private var blobsMissing = 0
    /** Bytes the referenced blobs are over the cache budget (kept, never evicted). */
    @Volatile private var blobsOverBudget = 0L
    private var lastOutbox: String? = null

    private fun <T> submit(work: () -> T): Future<T> = FutureTask(work).also(executor::execute)

    /** Process start or link change: the mirror items, missing blobs and secrets, then the outbox. */
    fun start(): Future<*> = submit {
        link.items(WearWire.PATH_MIRROR).forEach(::applyMirrorItem)
        fetchAll()
        sendOutbox()
    }

    /**
     * Mirror and blob items (phone → watch). A mirror event applies the item as it is now, not
     * the event's copy: an event queued before a newer context (a request reply, a later event)
     * would otherwise bring an older store epoch back and drop the outbox synced with the new one.
     */
    fun receive(items: List<WearItem>): Future<*> = submit {
        if (items.any { it.path == WearWire.PATH_MIRROR }) link.items(WearWire.PATH_MIRROR).forEach(::applyMirrorItem)
        if (items.any { it.path.startsWith(WearWire.PATH_BLOB) }) fetchAll()
    }

    /** A tap on a tile / complication / the app: the replica changes now, the outbox goes on the executor (the returned send). */
    fun tap(p: Placement, tap: JSONObject): Future<*> {
        WidgetStoreKeys.updateLocked(prefs(p.group)) { m ->
            own(p.group, m)
            WearWire.forwardTap(tap, p.group, p.widgetId, p.instance, null, m, now(), newId)
            remember(p.group, m)
            true
        }
        surfaces.redraw(setOf(p.group))
        return flush()
    }

    /** An action button of a mirrored live activity: queued for the phone app as `activity.<id>`. */
    fun activityTap(group: String, id: String, action: String): Future<*> {
        WidgetStoreKeys.updateLocked(prefs(group)) { m ->
            own(group, m)
            WearWire.forwardAction(action, group, "activity.$id", m, now(), newId)
            remember(group, m)
            true
        }
        return flush()
    }

    fun select(surface: String, id: Int, p: Placement?) {
        synchronized(WidgetStoreKeys.STORE_LOCK) {
            val ed = meta.edit()
            if (p == null) ed.remove("$surface:$id") else ed.putString("$surface:$id", p.key())
            ed.commit()
        }
    }

    /**
     * Whether [clicked] is a new click on [surface] [id]: false when it is the id this slot's
     * last request carried (a tile request repeats `lastClickableId`); recorded.
     */
    fun takeClick(surface: String, id: Int, clicked: String): Boolean = synchronized(WidgetStoreKeys.STORE_LOCK) {
        val key = "click:$surface:$id"
        val sha = Blobs.sha256(clicked.toByteArray())
        if (meta.getString(key, null) == sha) return false
        meta.edit().putString(key, sha).commit()
        true
    }

    fun selection(surface: String, id: Int): Placement? = meta.getString("$surface:$id", null)?.let(Placement::parse)

    fun groups(): List<String> = WireJson.list(WireJson.arr(meta.getString(KEY_GROUPS, null))).mapNotNull { it as? String }.sorted()

    fun maps(): Map<String, Map<String, String>> = groups().associateWith { snapshot(prefs(it)) }

    fun placements(): List<Placement> = Placements.all(maps())

    /** The outbox of every group to the phone: the durable item, then the fast request. */
    fun flush(): Future<*> = submit { sendOutbox() }

    /** `{pending, dropped, synced, lastError, blobsMissing, blobsOverBudget, secretsRev}`. */
    fun status(): JSONObject {
        val maps = maps()
        val revs = JSONObject()
        groups().forEach { g -> meta.getString(revKey(g), null)?.let { revs.put(g, it) } }
        return WearWire.outboxStatus(maps).put("lastError", lastError ?: JSONObject.NULL)
            .put("blobsMissing", blobsMissing).put("blobsOverBudget", blobsOverBudget).put("secretsRev", revs)
    }

    // ───────────────────────────── executor ─────────────────────────────

    private fun snapshot(p: SharedPreferences): Map<String, String> =
        p.all.mapNotNull { (k, v) -> (v as? String)?.let { k to it } }.toMap()

    private fun revKey(g: String) = "$KEY_REV$g"

    private fun idFile(g: String) = File(installDir, "outbox-$g")

    /** Drop [g]'s outbox (and its overlay) when this install did not make it (a restored backup). */
    private fun own(g: String, m: MutableMap<String, String>) {
        val id = WearWire.outbox(m)?.optString("id") ?: return
        val mine = idFile(g).takeIf { it.isFile }?.readText()
        if (id == mine) return
        m.remove(WearWire.OUTBOX)
        m.remove(WearWire.LOCAL)
        log("outbox $id of group=$g not made by this install (restored): a new outbox")
    }

    /** Record [g]'s outbox id as this install's. */
    private fun remember(g: String, m: Map<String, String>) {
        val id = WearWire.outbox(m)?.optString("id") ?: return
        val f = idFile(g)
        if (f.isFile && f.readText() == id) return
        installDir.mkdirs()
        f.writeText(id)
    }

    private fun applyMirrorItem(item: WearItem) {
        val bytes = item.bytes ?: link.asset(item, "ca") ?: return
        val ctx = WireJson.obj(String(bytes)) ?: return
        applyContext(ctx)
    }

    private fun applyContext(ctx: JSONObject) {
        val gs = WearWire.groupsOf(ctx)
        if (gs.isEmpty()) return
        register(gs)
        val redraw = sortedSetOf<String>()
        var outboxChanged = false
        val resent = ctx.has("resent")
        for (g in gs) {
            var a = WearWire.Applied(false, false, false, false)
            WidgetStoreKeys.updateLocked(prefs(g)) { m ->
                val before = HashMap(m)
                own(g, m)
                a = WearWire.applyContext(ctx, g, m, newId)
                remember(g, m)
                m != before
            }
            log("context applied group=$g mirrored=${a.mirrored} outbox=${a.outboxChanged} extras=${a.extrasChanged} epochChanged=${a.epochChanged}")
            if (a.epochChanged) {
                secrets.clear(g)
                synchronized(WidgetStoreKeys.STORE_LOCK) { meta.edit().remove(revKey(g)).commit() }
                log("epoch changed group=$g: secrets cleared")
            }
            if (a.mirrored || a.extrasChanged) redraw += g
            outboxChanged = outboxChanged || a.outboxChanged
        }
        val acts = ActivityMirror.read(ctx)
        val actText = WireJson.text(JSONObject(acts as Map<*, *>))
        if ((meta.getString(KEY_ACTIVITIES, null) ?: "{}") != actText) {
            synchronized(WidgetStoreKeys.STORE_LOCK) { meta.edit().putString(KEY_ACTIVITIES, actText).commit() }
            surfaces.activities(acts)
        }
        fetchAll()
        if (redraw.isNotEmpty()) surfaces.redraw(redraw)
        if (outboxChanged) sendOutbox(resent)
    }

    private fun register(gs: List<String>) {
        val known = groups().toSet()
        if (known.containsAll(gs)) return
        synchronized(WidgetStoreKeys.STORE_LOCK) { meta.edit().putString(KEY_GROUPS, JSONArray((known + gs).sorted()).toString()).commit() }
    }

    /** Blobs every group references and the cache lacks; secrets of groups with a new revision; then gc. */
    private fun fetchAll() {
        val extras = groups().associateWith { WearWire.storedExtras(snapshot(prefs(it))) }
        val referenced = extras.values.flatMap { it.blobs.values }.toSet()
        val missing = referenced.filterNot(blobs::has).sorted()
        var got = 0
        if (missing.isNotEmpty()) {
            val items = runCatching { link.items(WearWire.PATH_BLOB) }.getOrDefault(emptyList())
                .associateBy { it.path.removePrefix(WearWire.PATH_BLOB) }
            for (sha in missing) {
                val item = items[sha] ?: continue
                val b = link.asset(item, "b") ?: continue
                if (blobs.put(sha, b)) {
                    got++
                    log("blob stored sha=$sha bytes=${b.size}")
                } else {
                    log("blob refused sha=$sha (bytes do not match)")
                }
            }
        }
        blobsMissing = missing.size - got
        blobsOverBudget = blobs.gc(referenced)
        if (blobsOverBudget > 0) log("blobs over budget by $blobsOverBudget bytes (all referenced: kept)")
        if (got > 0) surfaces.redraw(extras.filterValues { e -> e.blobs.values.any { it in missing } }.keys)
        for ((g, e) in extras) syncSecrets(g, e)
    }

    private fun syncSecrets(g: String, e: Extras) {
        val stored = meta.getString(revKey(g), null)
        if (e.secretsRev == null) {
            if (stored != null) {
                secrets.clear(g)
                synchronized(WidgetStoreKeys.STORE_LOCK) { meta.edit().remove(revKey(g)).commit() }
                log("secrets deleted group=$g (the phone sends none)")
            }
            return
        }
        if (!ExtrasWire.needsSecrets(e, stored)) return
        val epoch = WidgetStoreKeys.read(prefs(g), WearWire.MIRROR_EPOCH) ?: return
        val reply = runCatching { link.request(WearWire.CAP_PHONE, WearWire.PATH_SECRETS, SecretsWire.request(epoch, g, e.secretsRev)) }
            .getOrNull()
        val parsed = reply?.let { SecretsWire.parse(it, epoch, g) }
        if (parsed == null) {
            log("secrets pull pending group=$g (no reachable phone)")
            return
        }
        val changed = parsed.values.filter { (k, v) -> secrets.get(g, k) != v }.keys
        if (parsed.rev == PhoneMirror.OFF) secrets.clear(g) else secrets.replace(g, parsed.values, parsed.hosts)
        synchronized(WidgetStoreKeys.STORE_LOCK) { meta.edit().putString(revKey(g), parsed.rev).commit() }
        log("secrets stored group=$g rev=${parsed.rev} names=${parsed.values.size}")
        if (changed.isNotEmpty()) surfaces.secretsChanged(g, changed)
        surfaces.redraw(setOf(g))
    }

    /** [resent]: the phone forced it; stamped, as an equal put reaches nothing. */
    private fun sendOutbox(resent: Boolean = false) {
        val maps = maps().filterValues { WearWire.outbox(it) != null }
        if (maps.isEmpty()) return
        val ctx = WearWire.outboxContext(maps)
        if (resent) ctx.put("resent", now())
        val text = WireJson.text(ctx)
        try {
            if (text != lastOutbox) {
                link.put(WearWire.PATH_OUTBOX, text.toByteArray())
                lastOutbox = text
            }
            val pending = maps.values.any { (WearWire.outbox(it)?.optJSONArray("envelopes")?.length() ?: 0) > 0 }
            if (!pending) return
            val reply = link.request(WearWire.CAP_PHONE, WearWire.PATH_OUTBOX, text.toByteArray())
            log("outbox sent pending=$pending via=${if (reply != null) "request" else "item"}")
            reply?.let { WireJson.obj(String(it)) }?.let(::applyContext)
            lastError = null
        } catch (e: WearLinkError) {
            lastError = e.kind
            log("outbox send failed: ${e.kind}")
        }
    }

    companion object {
        const val META_PREFS = "__tauri_wear__"
        private const val KEY_GROUPS = "groups"
        private const val KEY_REV = "secretsRev:"
        private const val KEY_ACTIVITIES = "activities"
    }
}
