package git.s00d.widgets.wear

import git.s00d.widgets.Resolve
import git.s00d.widgets.WidgetStoreKeys
import git.s00d.widgets.putText
import git.s00d.widgets.text
import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/**
 * The ADR 0013 mirror wire on Wear OS (ADR 0014 §3), pure over store snapshots. Phone side:
 * port of `ios/Sources/WatchBridge.swift`; watch side: port of `TauriWatchMirror` /
 * `TauriWidgetDataStore` (apply, outbox, local overlay, forwardTap). Every group, not one.
 * Pinned by `tests/fixtures/watch/{mirror,outbox,reset,extras}.json`.
 */
object WearWire {
    const val VERSION = 1
    val MIRRORED_PREFIXES = listOf("config:", "data:", "state:", "instances:", "source-due:", "controls")

    /** Every Data Layer path of the plugin starts with it (the listener services' filter). */
    const val PATH_PREFIX = "/tauri-widgets/"
    const val PATH_MIRROR = "/tauri-widgets/v1/mirror"
    const val PATH_OUTBOX = "/tauri-widgets/v1/outbox"
    const val PATH_BLOB = "/tauri-widgets/v1/blob/"
    const val PATH_SECRETS = "/tauri-widgets/v1/secrets"
    const val CAP_PHONE = "tauri_widgets_phone"
    const val CAP_WATCH = "tauri_widgets_wear"

    // Phone store keys (not mirrored).
    const val EPOCH = "__watch_epoch__"
    const val APPLIED = "__watch_applied__"
    /** `{outboxId: ms}`: when each outbox id last applied a tap; ids silent past [APPLIED_TTL_MS] leave [APPLIED]. */
    const val APPLIED_SEEN = "__watch_applied_seen__"
    const val INFLIGHT = "__watch_inflight__"
    // Watch store keys.
    const val MIRROR_NONCE = "__mirror_nonce__"
    const val MIRROR_EPOCH = "__mirror_epoch__"
    const val MIRROR_EXTRAS = "__mirror_extras__"
    const val OUTBOX = "__watch_outbox__"
    const val LOCAL = "__watch_local__"
    /** The phone's last `resent` stamp answered: a redelivered forced context sends nothing. */
    const val RESENT = "__watch_resent__"

    const val OUTBOX_CAP = 64
    const val OUTBOX_BUDGET = 32 * 1024
    /** Largest context sent inline in the mirror item; above it the context goes as an Asset. */
    const val INLINE_MAX = 90 * 1024
    /** An outbox id that applied nothing for this long is forgotten (its watch app is gone). */
    const val APPLIED_TTL_MS = 30L * 24 * 60 * 60 * 1000

    private const val PENDING = WidgetStoreKeys.PENDING_ACTIONS
    private const val NONCE = WidgetStoreKeys.META_NONCE

    private fun uuid(): String = UUID.randomUUID().toString().uppercase()

    /** One watch outbox of a context: envelope `i` has seq `seqStart + i`; `peer` is the phone
     *  store epoch the watch synced with (null before its first phone context). */
    data class Outbox(val group: String, val id: String, val peer: String?, val seqStart: Long, val envelopes: JSONArray)

    // ───────────────────────────── phone ─────────────────────────────

    fun subset(map: Map<String, String>): Map<String, String> =
        map.filterKeys { k -> MIRRORED_PREFIXES.any { k.startsWith(it) } }.toSortedMap()

    /** A random store epoch when [map] has none; true when it was added. */
    fun ensureEpoch(map: MutableMap<String, String>, newId: () -> String = ::uuid): Boolean {
        if (!map.text(EPOCH).isNullOrEmpty()) return false
        map.putText(EPOCH, newId())
        return true
    }

    /** The applied seq per watch outbox id. */
    fun applied(map: Map<String, String>): Map<String, Long> {
        val o = WireJson.obj(map.text(APPLIED)) ?: return emptyMap()
        return o.keys().asSequence().mapNotNull { k -> WireJson.seq(o.opt(k))?.let { k to it } }.toMap()
    }

    /** In-flight watch envelopes per outbox id. */
    fun inflight(map: Map<String, String>): Map<String, List<JSONObject>> {
        val o = WireJson.obj(map.text(INFLIGHT)) ?: return emptyMap()
        return o.keys().asSequence().associateWith { k -> WireJson.list(o.optJSONArray(k)).mapNotNull { it as? JSONObject } }
    }

    private fun same(a: JSONObject, b: JSONObject): Boolean =
        WireJson.seq(a.opt("ts")) == WireJson.seq(b.opt("ts")) &&
            a.opt("widgetId") as? String == b.opt("widgetId") as? String &&
            a.opt("action") as? String == b.opt("action") as? String

    /** Seqs of the in-flight envelopes the queue still holds, per outbox id. */
    fun queuedSeqs(map: Map<String, String>): Map<String, List<Long>> {
        val queue = WireJson.list(WireJson.arr(map.text(PENDING))).mapNotNull { it as? JSONObject }
        return inflight(map).mapValues { (_, entries) ->
            entries.filter { e -> queue.any { same(it, e) } }.mapNotNull { WireJson.seq(it.opt("seq")) }
        }.filterValues { it.isNotEmpty() }
    }

    /**
     * `{v, groups: {g: {epoch, nonce, map, …extras}}, activities?, ack?, taken?}` from each
     * group's snapshot (`WatchBridge.context` plus the ADR 0014 fields).
     */
    fun context(
        maps: Map<String, Map<String, String>>,
        extras: Map<String, Extras> = emptyMap(),
        activities: JSONObject? = null,
    ): JSONObject {
        val groups = JSONObject()
        val ack = JSONObject()
        val taken = JSONObject()
        for ((group, map) in maps.toSortedMap()) {
            val entry = JSONObject()
                .put("nonce", map.text(NONCE)?.toLongOrNull() ?: 0L)
                .put("map", JSONObject(subset(map) as Map<*, *>))
            map.text(EPOCH)?.let { entry.put("epoch", it) }
            extras[group]?.let { ExtrasWire.write(entry, it) }
            groups.put(group, entry)
            val seqs = applied(map)
            if (seqs.isNotEmpty()) ack.put(group, JSONObject(seqs.toSortedMap() as Map<*, *>))
            val waiting = queuedSeqs(map).mapValues { (_, s) -> s.min() - 1 }
            if (waiting.isNotEmpty()) taken.put(group, JSONObject(waiting.toSortedMap() as Map<*, *>))
        }
        val out = JSONObject().put("v", VERSION).put("groups", groups)
        if (activities != null && activities.length() > 0) out.put("activities", activities)
        if (ack.length() > 0) out.put("ack", ack)
        if (taken.length() > 0) out.put("taken", taken)
        return out
    }

    /** What the watch needs, without the nonces: the groups (with the ADR 0014 fields), the
     *  ack, `taken` (a tap the app took without writing state clears the watch's overlay) and
     *  `activities`. */
    fun digest(context: JSONObject): String {
        val groups = JSONObject(context.optJSONObject("groups")?.toString() ?: "{}")
        groups.keys().forEach { g -> groups.optJSONObject(g)?.remove("nonce") }
        val d = JSONObject().put("groups", groups).put("ack", context.optJSONObject("ack") ?: JSONObject())
            .put("taken", context.optJSONObject("taken") ?: JSONObject())
        context.optJSONObject("activities")?.let { d.put("activities", it) }
        return Blobs.sha256(WireJson.text(d).toByteArray())
    }

    /** The outboxes of a watch context; foreign versions, non App Group ids and entries
     *  without `id` or `seqStart` are dropped (trust boundary). */
    fun outboxes(context: JSONObject): List<Outbox> {
        if (WireJson.seq(context.opt("v")) != VERSION.toLong()) return emptyList()
        val o = context.optJSONObject("outbox") ?: return emptyList()
        return o.keys().asSequence().sorted().mapNotNull { g ->
            val e = o.optJSONObject(g) ?: return@mapNotNull null
            val id = (e.opt("id") as? String)?.takeIf { it.isNotEmpty() } ?: return@mapNotNull null
            val start = WireJson.seq(e.opt("seqStart")) ?: return@mapNotNull null
            if (!isAppGroup(g)) return@mapNotNull null
            Outbox(g, id, e.opt("peer") as? String, start, e.optJSONArray("envelopes") ?: JSONArray())
        }.toList()
    }

    fun isAppGroup(id: String): Boolean =
        id.startsWith("group.") && id.length > 6 &&
            id.all { it in 'a'..'z' || it in 'A'..'Z' || it in '0'..'9' || it == '.' || it == '_' || it == '-' }

    /**
     * Exactly once into one group's map (`WatchBridge.apply`): only an outbox synced with this
     * store's epoch; envelopes above the id's applied seq join `pending_actions` (malformed ones
     * dropped, their seq consumed) and the seq moves, in the same map. True when it changed.
     * [nowMs] > 0 stamps the id in [APPLIED_SEEN] and forgets ids silent past [APPLIED_TTL_MS].
     */
    fun apply(box: Outbox, map: MutableMap<String, String>, nowMs: Long = 0L): Boolean {
        val epoch = map.text(EPOCH)
        if (box.envelopes.length() == 0 || epoch == null || box.peer != epoch) return false
        val seqs = applied(map).toMutableMap()
        val done = seqs[box.id] ?: 0L
        val last = box.seqStart + box.envelopes.length() - 1
        if (last <= done) return false
        val fresh = (0 until box.envelopes.length())
            .filter { box.seqStart + it > done }
            .mapNotNull { i -> envelope(box.envelopes.opt(i))?.let { (box.seqStart + i) to it } }
        if (fresh.isNotEmpty()) map.putText(PENDING, appendEnvelopes(map.text(PENDING), fresh.map { it.second }, box.group))
        val still = queuedSeqs(map)
        val flying = inflight(map).mapValues { (_, entries) ->
            entries.filter { e -> WireJson.seq(e.opt("seq"))?.let { n -> still.values.any { n in it } } == true }
        }.filterValues { it.isNotEmpty() }.toMutableMap()
        val mine = flying[box.id].orEmpty() + fresh.map { (seq, env) ->
            JSONObject().put("seq", seq).put("ts", env.opt("ts") ?: 0).put("widgetId", env.opt("widgetId") ?: "")
                .put("action", env.opt("action") ?: "")
        }
        if (mine.isEmpty()) flying.remove(box.id) else flying[box.id] = mine
        if (flying.isEmpty()) map.remove(INFLIGHT)
        else map.putText(INFLIGHT, WireJson.text(JSONObject(flying.mapValues { JSONArray(it.value) } as Map<*, *>)))
        seqs[box.id] = last
        if (nowMs > 0) prune(seqs, map, box.id, nowMs)
        map.putText(APPLIED, WireJson.text(JSONObject(seqs as Map<*, *>)))
        return true
    }

    /** [id] seen at [nowMs]; ids without a stamp get one now, those silent past the TTL leave [seqs]. */
    private fun prune(seqs: MutableMap<String, Long>, map: MutableMap<String, String>, id: String, nowMs: Long) {
        val seen = WireJson.obj(map.text(APPLIED_SEEN))?.let { o ->
            o.keys().asSequence().mapNotNull { k -> WireJson.seq(o.opt(k))?.let { k to it } }.toMap()
        }.orEmpty().toMutableMap()
        seqs.keys.forEach { seen.putIfAbsent(it, nowMs) }
        seen[id] = nowMs
        seen.filterValues { nowMs - it > APPLIED_TTL_MS }.keys.forEach { seqs.remove(it); seen.remove(it) }
        seen.keys.retainAll(seqs.keys)
        map.putText(APPLIED_SEEN, WireJson.text(JSONObject(seen.toSortedMap() as Map<*, *>)))
    }

    /** A watch envelope as the queue stores it (without `group`), or null when malformed. */
    private fun envelope(raw: Any?): JSONObject? {
        val e = raw as? JSONObject ?: return null
        val action = (e.opt("action") as? String)?.takeIf { it.isNotEmpty() } ?: return null
        val widgetId = (e.opt("widgetId") as? String)?.takeIf { it.isNotEmpty() } ?: return null
        val out = JSONObject().put("action", action).put("widgetId", widgetId).put("ts", (e.opt("ts") as? Number) ?: 0)
        when (val p = e.opt("payload")) {
            is String -> out.put("payload", p)
            null, JSONObject.NULL -> {}
            else -> return null
        }
        return out
    }

    /** `pending_actions` with [envs] appended, each with `group` set. */
    fun appendEnvelopes(raw: String?, envs: List<JSONObject>, group: String): String {
        val queue = WireJson.list(WireJson.arr(raw)).toMutableList()
        envs.forEach { queue.add(JSONObject(it.toString()).put("group", group)) }
        return WireJson.text(JSONArray(queue))
    }

    /**
     * A received outbox that changed nothing yet is synced with another epoch, or ends past the
     * id's applied seq [done] (the seq before this outbox), means the watch missed the latest
     * context: send it again (`resent`). A stale item whose taps are all applied needs nothing:
     * the phone's current item reaches the watch anyway. So does an empty outbox: it holds no
     * tap to send again, and after a phone store reset its `seqStart` stays past the new
     * store's applied seq forever (a forced context made it resend the same item, endlessly).
     */
    fun needsResend(box: Outbox, applied: Boolean, epoch: String?, done: Long): Boolean =
        !applied && (box.peer != epoch || (box.envelopes.length() > 0 && box.seqStart + box.envelopes.length() - 1 > done))

    // ───────────────────────────── watch ─────────────────────────────

    data class Applied(val mirrored: Boolean, val outboxChanged: Boolean, val extrasChanged: Boolean, val epochChanged: Boolean)

    /** The context's groups that pass [isAppGroup], sorted (wrong `v`: none). */
    fun groupsOf(context: JSONObject): List<String> {
        if (WireJson.seq(context.opt("v")) != VERSION.toLong()) return emptyList()
        val g = context.optJSONObject("groups") ?: return emptyList()
        return g.keys().asSequence().filter(::isAppGroup).sorted().toList()
    }

    /**
     * A phone context applied to [group]'s watch store [map]: the mirror (`applyMirror`, local
     * taps kept while the phone app has not taken them), the extras, then the outbox synced with
     * the phone epoch and acked (`syncWatchOutbox`). A redelivered or replayed context changes
     * nothing; the caller writes [map] when it differs from before.
     */
    fun applyContext(
        context: JSONObject, group: String, map: MutableMap<String, String>, newId: () -> String = ::uuid,
    ): Applied {
        val none = Applied(false, false, false, false)
        if (WireJson.seq(context.opt("v")) != VERSION.toLong()) return none
        val entry = context.optJSONObject("groups")?.optJSONObject(group) ?: return none
        val epoch = (entry.opt("epoch") as? String)?.takeIf { it.isNotEmpty() }
        val mirrorEpoch = map.text(MIRROR_EPOCH)
        val epochChanged = epoch != null && mirrorEpoch != null && mirrorEpoch != epoch
        val ack = context.optJSONObject("ack")?.optJSONObject(group)
        var mirrored = false
        var extrasChanged = false
        val raw = entry.optJSONObject("map")
        if (raw != null) {
            val incoming = raw.keys().asSequence().mapNotNull { k -> (raw.opt(k) as? String)?.let { k to it } }.toMap()
            val handled = JSONObject(ack?.toString() ?: "{}")
            context.optJSONObject("taken")?.optJSONObject(group)?.let { t -> t.keys().forEach { handled.put(it, t.opt(it)) } }
            val nonce = WireJson.seq(entry.opt("nonce")) ?: 0L
            val stale = epoch != null && mirrorEpoch == epoch && nonce < (map.text(MIRROR_NONCE)?.toLongOrNull() ?: 0L)
            mirrored = applyMirror(map, incoming, nonce, epoch, handled)
            // Extras change without a store write (a new image, response or secrets revision).
            if (!stale) {
                val extras = ExtrasWire.text(ExtrasWire.read(entry))
                if (map.text(MIRROR_EXTRAS) != extras) {
                    map.putText(MIRROR_EXTRAS, extras)
                    extrasChanged = true
                }
            }
        }
        // The phone's forced resend (`resent`): it got an older outbox than our last. Send again,
        // once per stamp (the same context is redelivered when the link comes back).
        val stamp = (context.opt("resent") as? Number)?.toLong()?.toString()
        val forced = stamp != null && map.text(RESENT) != stamp
        if (forced) map.putText(RESENT, stamp)
        val outboxChanged = (epoch?.let { syncOutbox(map, it, ack, newId) } ?: false) || forced
        return Applied(mirrored, outboxChanged, extrasChanged, epochChanged)
    }

    /** `TauriWidgetDataStore.applyMirror` over a snapshot: true when the mirrored keys changed
     *  (the nonce / epoch stamps may move without it). */
    private fun applyMirror(
        map: MutableMap<String, String>, mirrored: Map<String, String>, nonce: Long, epoch: String?, handled: JSONObject,
    ): Boolean {
        val seen = map.text(MIRROR_NONCE)?.toLongOrNull() ?: 0L
        val sameEpoch = epoch != null && map.text(MIRROR_EPOCH) == epoch
        if (sameEpoch && nonce < seen) return false
        val isMirrored = { k: String -> MIRRORED_PREFIXES.any { k.startsWith(it) } }
        val incoming = mirrored.filterKeys(isMirrored).toMutableMap()
        val local = local(map)
        val done = WireJson.seq(handled.opt(outbox(map)?.optString("id") ?: ""))
        val kept = sortedMapOf<String, JSONObject>()
        for ((key, e) in local) {
            val seq = WireJson.seq(e.opt("seq")) ?: 0L
            val base = e.opt("base") as? String
            if (incoming.text(key) == base && (done == null || seq > done)) {
                incoming.putText(key, e.opt("local") as? String)
                kept[key] = e
            }
        }
        val changed = map.filterKeys(isMirrored) != incoming || kept.size != local.size
        val newer = epoch != null && (!sameEpoch || nonce > seen)
        if (!changed && !newer) return false
        if (changed) {
            map.keys.filter(isMirrored).forEach { map.remove(it) }
            map.putAll(incoming)
            setLocal(map, kept)
        }
        map.putText(MIRROR_NONCE, nonce.toString())
        map.putText(MIRROR_EPOCH, epoch)
        return changed
    }

    /** The extras last applied to the watch store. */
    fun storedExtras(map: Map<String, String>): Extras = ExtrasWire.parse(map.text(MIRROR_EXTRAS))

    /** The watch outbox `{id, peer?, seqStart, envelopes, dropped}`, or null before the first tap / context. */
    fun outbox(map: Map<String, String>): JSONObject? =
        WireJson.obj(map.text(OUTBOX))?.takeIf { (it.opt("id") as? String)?.isNotEmpty() == true }

    private fun newOutbox(peer: String?, newId: () -> String): JSONObject =
        JSONObject().put("id", newId()).put("seqStart", 1).put("envelopes", JSONArray()).put("dropped", 0)
            .also { o -> peer?.let { o.put("peer", it) } }

    private fun envelopesOf(box: JSONObject) = box.optJSONArray("envelopes") ?: JSONArray()

    private fun dropOldest(count: Int, box: JSONObject) {
        val env = envelopesOf(box)
        val n = minOf(count, env.length())
        if (n <= 0) return
        box.put("envelopes", JSONArray(WireJson.list(env).drop(n)))
        box.put("seqStart", (WireJson.seq(box.opt("seqStart")) ?: 1L) + n)
        box.put("dropped", (WireJson.seq(box.opt("dropped")) ?: 0L) + n)
    }

    private fun setOutbox(map: MutableMap<String, String>, box: JSONObject) {
        map.putText(OUTBOX, WireJson.text(box))
    }

    private fun local(map: Map<String, String>): Map<String, JSONObject> {
        val o = WireJson.obj(map.text(LOCAL)) ?: return emptyMap()
        return o.keys().asSequence().mapNotNull { k -> o.optJSONObject(k)?.let { k to it } }.toMap()
    }

    private fun setLocal(map: MutableMap<String, String>, local: Map<String, JSONObject>) {
        map.putText(LOCAL, if (local.isEmpty()) null else WireJson.text(JSONObject(local as Map<*, *>)))
    }

    /** `syncWatchOutbox`: true when the outbox changed (the local overlay may change without it). */
    fun syncOutbox(map: MutableMap<String, String>, epoch: String, ack: JSONObject?, newId: () -> String = ::uuid): Boolean {
        if (epoch.isEmpty()) return false
        val before = outbox(map)
        val box = before?.let { JSONObject(it.toString()) } ?: newOutbox(epoch, newId)
        (box.opt("peer") as? String)?.let { if (it != epoch) dropOldest(envelopesOf(box).length(), box) }
        box.put("peer", epoch)
        val id = box.optString("id")
        val acked = WireJson.seq(ack?.opt(id))
        if (acked != null) {
            val start = WireJson.seq(box.opt("seqStart")) ?: 1L
            if (acked >= start) {
                val n = minOf(acked - start + 1, envelopesOf(box).length().toLong()).toInt()
                dropOldest(n, box)
                box.put("dropped", (WireJson.seq(box.opt("dropped")) ?: 0L) - n)
            }
        }
        val localChanged = settleLocal(map, box, acked)
        val boxChanged = before == null || WireJson.text(box) != WireJson.text(before)
        if (boxChanged || localChanged) setOutbox(map, box)
        return boxChanged
    }

    private fun settleLocal(map: MutableMap<String, String>, box: JSONObject, acked: Long?): Boolean {
        val local = local(map).toMutableMap()
        if (local.isEmpty()) return false
        val start = WireJson.seq(box.opt("seqStart")) ?: 1L
        var changed = false
        for ((key, e) in local.toMap()) {
            val seq = WireJson.seq(e.opt("seq")) ?: 0L
            if (e.optBoolean("acked")) continue
            if (acked != null && seq <= acked) {
                local[key] = JSONObject(e.toString()).put("acked", true)
                changed = true
            } else if (seq < start) {
                map.putText(key, e.opt("base") as? String)
                local.remove(key)
                changed = true
            }
        }
        if (changed) setLocal(map, local)
        return changed
    }

    private fun boxContext(group: String, box: JSONObject): JSONObject {
        val wire = JSONObject(box.toString())
        wire.remove("dropped")
        return JSONObject().put("v", VERSION).put("outbox", JSONObject().put(group, wire))
    }

    /**
     * `{v, outbox: {g: {id, peer?, seqStart, envelopes}}}` of every group with an outbox
     * (`dropped` stays home). Each outbox fits [OUTBOX_BUDGET] alone; groups that would push the
     * whole context past it wait for the next send (as `TauriWatchMirror.outboxContext`), so the
     * one item stays far under the Data Layer's 100 KB.
     */
    fun outboxContext(maps: Map<String, Map<String, String>>): JSONObject {
        val all = JSONObject()
        var size = 0
        for ((g, map) in maps.toSortedMap()) {
            val box = outbox(map) ?: continue
            val wire = boxContext(g, box).getJSONObject("outbox").getJSONObject(g)
            val bytes = WireJson.text(JSONObject().put(g, wire)).toByteArray().size
            if (all.length() > 0 && size + bytes > OUTBOX_BUDGET) continue
            all.put(g, wire)
            size += bytes
        }
        return JSONObject().put("v", VERSION).put("outbox", all)
    }

    /**
     * The watch's tap (`TauriWidgetDataStore.forwardTap`): `set` (filled from the local state)
     * written to the replica so it shows at once, the raw tap queued as `$tap` with the next
     * seq; past [OUTBOX_CAP] envelopes or [OUTBOX_BUDGET] bytes the oldest are dropped.
     * [defaults]: the config's `state`; null reads it from the placement's stored config.
     */
    fun forwardTap(
        tap: JSONObject, group: String, widgetId: String, instance: String?, defaults: Any?,
        map: MutableMap<String, String>, nowMs: Long, newId: () -> String = ::uuid,
    ) {
        val inst = instance?.takeIf { it.isNotEmpty() }
        val stateDefaults = defaults ?: Placements.configText(map, widgetId, inst)?.let { WireJson.obj(it)?.opt("state") }
        val current = WidgetStoreKeys.readState({ map.text(it) }, widgetId, inst, stateDefaults)
        val filled = Resolve.fillTap(tap, current) as? JSONObject ?: tap
        val box = outbox(map)?.let { JSONObject(it.toString()) } ?: newOutbox(null, newId)
        val patch = filled.optJSONObject("set")
        if (patch != null && patch.length() > 0) {
            val key = WidgetStoreKeys.STATE_PREFIX + WidgetStoreKeys.scopedId(widgetId, inst)
            val base = map.text(key)
            val next = WireJson.text(WidgetStoreKeys.nextState(base, WidgetStoreKeys.applySet(current, patch)))
            map.putText(key, next)
            if (next != base) {
                val local = local(map).toMutableMap()
                val e = local[key]?.let { JSONObject(it.toString()) } ?: JSONObject().put("base", base ?: JSONObject.NULL)
                e.put("local", next)
                e.put("seq", (WireJson.seq(box.opt("seqStart")) ?: 1L) + envelopesOf(box).length())
                e.remove("acked")
                local[key] = e
                setLocal(map, local)
            }
        }
        val payload = JSONObject().put("instance", inst ?: JSONObject.NULL)
        for (k in listOf("set", "action", "payload")) payload.put(k, tap.opt(k) ?: JSONObject.NULL)
        envelopesOf(box).put(
            JSONObject().put("action", WidgetStoreKeys.TAP_ACTION).put("payload", WireJson.text(payload))
                .put("ts", nowMs).put("widgetId", widgetId),
        )
        box.put("envelopes", envelopesOf(box))
        dropOldest(envelopesOf(box).length() - OUTBOX_CAP, box)
        while (envelopesOf(box).length() > 0 && WireJson.text(boxContext(group, box)).toByteArray().size > OUTBOX_BUDGET) {
            dropOldest(1, box)
        }
        settleLocal(map, box, null)
        setOutbox(map, box)
    }

    /** A plain action envelope (a live activity button: `widgetId = activity.<id>`) queued like a tap. */
    fun forwardAction(
        action: String, group: String, widgetId: String, map: MutableMap<String, String>, nowMs: Long,
        newId: () -> String = ::uuid,
    ) {
        val box = outbox(map)?.let { JSONObject(it.toString()) } ?: newOutbox(null, newId)
        envelopesOf(box).put(JSONObject().put("action", action).put("ts", nowMs).put("widgetId", widgetId))
        dropOldest(envelopesOf(box).length() - OUTBOX_CAP, box)
        while (envelopesOf(box).length() > 0 && WireJson.text(boxContext(group, box)).toByteArray().size > OUTBOX_BUDGET) {
            dropOldest(1, box)
        }
        settleLocal(map, box, null)
        setOutbox(map, box)
    }

    /** `{pending, dropped, synced}` summed over the groups' outboxes (`synced`: every outbox has a peer). */
    fun outboxStatus(maps: Map<String, Map<String, String>>): JSONObject {
        val boxes = maps.values.mapNotNull { outbox(it) }
        return JSONObject()
            .put("pending", boxes.sumOf { envelopesOf(it).length() })
            .put("dropped", boxes.sumOf { WireJson.seq(it.opt("dropped")) ?: 0L })
            .put("synced", boxes.isNotEmpty() && boxes.all { it.opt("peer") is String })
    }
}
