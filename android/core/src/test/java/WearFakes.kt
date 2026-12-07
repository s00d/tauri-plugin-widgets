package git.s00d.widgets

import git.s00d.widgets.wear.Blobs
import git.s00d.widgets.wear.SecretsSource
import git.s00d.widgets.wear.WatchMirror
import git.s00d.widgets.wear.WatchSecrets
import git.s00d.widgets.wear.WearItem
import git.s00d.widgets.wear.WearLink
import git.s00d.widgets.wear.WearLinkError
import git.s00d.widgets.wear.WearWire
import org.json.JSONObject
import java.util.concurrent.Executor

/** Runs queued work only when the test drains it. */
class ManualExecutor : Executor {
    private val queue = ArrayDeque<Runnable>()
    override fun execute(command: Runnable) { queue.addLast(command) }
    /** Runs everything queued, including work queued meanwhile; the count run. */
    fun drain(): Int {
        var n = 0
        while (queue.isNotEmpty()) { queue.removeFirst().run(); n++ }
        return n
    }
    val pending: Int get() = queue.size
}

class FakeClock(var ms: Long = 1_765_100_000_000L) { fun now() = ms }

/**
 * The Wearable Data Layer between nodes, in memory (ADR 0014 §10.1). Each node sees its own
 * items at once and the others' after [deliver] (when both are online), which also queues
 * `onDataChanged` to the node's handler; an identical put changes nothing and queues nothing.
 * Assets are stored by digest (deduped). `request` runs the peer's handler synchronously when
 * both are online, else returns null. [dropNext] / [duplicateNext] disturb the next event.
 */
class FakeWearNetwork(vararg nodeCaps: Pair<String, String>) {
    private val caps = linkedMapOf(*nodeCaps)
    private val views = caps.keys.associateWith { linkedMapOf<Pair<String, String>, WearItem>() }
    private val assetStore = HashMap<String, ByteArray>()
    private val online = caps.keys.associateWith { true }.toMutableMap()
    private val syncs = ArrayDeque<Triple<String, Pair<String, String>, Boolean>>() // target, key, deleted
    private val events = ArrayDeque<Pair<String, Any>>() // target, items | CAPABILITY
    val onData = HashMap<String, (List<WearItem>) -> Unit>()
    val onRequest = HashMap<String, (String, ByteArray) -> ByteArray?>()
    val onCapability = HashMap<String, () -> Unit>()
    private var drop = mutableMapOf<String, Int>()
    private var dup = mutableMapOf<String, Int>()
    val requests = mutableListOf<Triple<String, String, String>>() // from, path, text

    /** Every item payload and asset ever put, as text (the secrets scan). */
    val everPut = mutableListOf<String>()

    fun dropNext(kind: String) { drop[kind] = (drop[kind] ?: 0) + 1 }
    /** The link heals: disturbances not yet used are forgotten (they belong to the run before). */
    fun calm() { drop.clear(); dup.clear() }
    fun duplicateNext(kind: String) { dup[kind] = (dup[kind] ?: 0) + 1 }
    private fun take(m: MutableMap<String, Int>, kind: String): Boolean =
        (m[kind] ?: 0).let { if (it > 0) { m[kind] = it - 1; true } else false }

    fun disconnect(node: String) { online[node] = false }
    fun connect(node: String) {
        online[node] = true
        caps.keys.filter { online[it] == true }.forEach { events.addLast(it to CAPABILITY) }
    }
    fun isOnline(node: String) = online[node] == true

    /** Syncs and events whose nodes are online, in order; the handlers run here. Count run. */
    fun deliver(): Int {
        var n = 0
        val waiting = ArrayDeque<Triple<String, Pair<String, String>, Boolean>>()
        while (syncs.isNotEmpty()) {
            val s = syncs.removeFirst()
            val (target, key, deleted) = s
            if (online[target] != true || online[key.first] != true) { waiting.addLast(s); continue }
            val view = views.getValue(target)
            if (deleted) { view.remove(key); continue }
            val item = views.getValue(key.first)[key] ?: continue
            if (view[key] == item) continue
            view[key] = item
            if (take(drop, "data")) continue
            events.addLast(target to listOf(item))
            if (take(dup, "data")) events.addLast(target to listOf(item))
        }
        syncs.addAll(waiting)
        val later = ArrayDeque<Pair<String, Any>>()
        while (events.isNotEmpty()) {
            val (target, what) = events.removeFirst()
            if (online[target] != true) { later.addLast(target to what); continue }
            @Suppress("UNCHECKED_CAST")
            if (what === CAPABILITY) onCapability[target]?.invoke() else onData[target]?.invoke(what as List<WearItem>)
            n++
        }
        events.addAll(later)
        return n
    }

    fun items(node: String): List<WearItem> = views.getValue(node).values.toList()

    fun link(node: String): WearLink = object : WearLink {
        override fun available() = online[node] == true
        override fun put(path: String, bytes: ByteArray?, assets: Map<String, ByteArray>) {
            val digests = assets.mapValues { (_, b) -> Blobs.sha256(b).also { assetStore[it] = b } }
            bytes?.let { everPut += String(it) }
            assets.values.forEach { everPut += String(it) }
            val item = WearItem(node, path, bytes, digests)
            val key = node to path
            val view = views.getValue(node)
            if (view[key] == item) return
            view[key] = item
            caps.keys.filter { it != node }.forEach { syncs.addLast(Triple(it, key, false)) }
        }
        override fun delete(path: String) {
            val key = node to path
            views.getValue(node).remove(key)
            caps.keys.filter { it != node }.forEach { syncs.addLast(Triple(it, key, true)) }
        }
        // As GMS: a `/`-terminated path lists what is under it, any other path only itself.
        override fun items(path: String) = views.getValue(node).values.filter {
            if (path.endsWith("/")) it.path.startsWith(path) else it.path == path
        }
        override fun asset(item: WearItem, name: String) = item.assets[name]?.let { assetStore[it] }
        override fun request(capability: String, path: String, bytes: ByteArray): ByteArray? {
            if (online[node] != true) return null
            val peer = caps.entries.firstOrNull { it.value == capability && it.key != node && online[it.key] == true }?.key ?: return null
            requests += Triple(node, path, String(bytes))
            if (take(drop, "request")) return null
            return onRequest[peer]?.invoke(path, bytes)
        }
        override fun nodes(capability: String) =
            if (online[node] != true) emptyList() else caps.filter { it.value == capability && it.key != node && online[it.key] == true }.keys.toList()
        override fun connected() = if (online[node] != true) emptyList() else caps.keys.filter { it != node && online[it] == true }
    }

    /** A link whose puts fail with [kind]. */
    fun failing(node: String, kind: String): WearLink = object : WearLink by link(node) {
        override fun put(path: String, bytes: ByteArray?, assets: Map<String, ByteArray>) = throw WearLinkError(kind, "fake")
    }

    companion object { private val CAPABILITY = Any() }
}

class FakeSurfaces : WatchMirror.Surfaces {
    val redraws = mutableListOf<Set<String>>()
    val activitySnapshots = mutableListOf<Map<String, JSONObject>>()
    override fun redraw(groups: Set<String>) { redraws += groups }
    override fun activities(snapshot: Map<String, JSONObject>) { activitySnapshots += snapshot }
    val secretsChanged = mutableListOf<Pair<String, Set<String>>>()
    override fun secretsChanged(group: String, names: Set<String>) { secretsChanged += group to names }
}

class FakeSecretsSource(
    var on: Boolean = true,
    val hostList: MutableList<String> = mutableListOf(),
    val values: MutableMap<Pair<String, String>, String> = mutableMapOf(),
    val revs: MutableMap<String, String> = mutableMapOf(),
) : SecretsSource {
    override fun enabled() = on
    override fun hosts() = hostList.toList()
    override fun get(group: String, name: String) = values[group to name]
    override fun rev(group: String) = revs[group]
}

class FakeWatchSecrets : WatchSecrets {
    val values = mutableMapOf<String, Map<String, String>>()
    val hostsBy = mutableMapOf<String, List<String>>()
    override fun get(group: String, name: String) = values[group]?.get(name)
    override fun hosts(group: String) = hostsBy[group].orEmpty()
    override fun replace(group: String, values: Map<String, String>, hosts: List<String>) {
        this.values[group] = values.toMap(); hostsBy[group] = hosts
    }
    override fun clear(group: String) { values.remove(group); hostsBy.remove(group) }
}

/** Node names and capabilities of the stories. */
fun phoneAndWatches(vararg watches: String) =
    FakeWearNetwork("phone" to WearWire.CAP_PHONE, *watches.map { it to WearWire.CAP_WATCH }.toTypedArray())
