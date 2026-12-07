package git.s00d.widgets

import android.content.Context
import android.content.SharedPreferences
import androidx.test.core.app.ApplicationProvider
import git.s00d.widgets.wear.BlobStore
import git.s00d.widgets.wear.PhoneBlobs
import git.s00d.widgets.wear.PhoneMirror
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.WatchMirror
import git.s00d.widgets.wear.WearLink
import git.s00d.widgets.wear.WearWire
import git.s00d.widgets.wear.WireJson
import org.json.JSONObject
import java.io.File

/**
 * A phone and watches over a [FakeWearNetwork], each with its own prefs (Robolectric), executor
 * and blob dir; [settle] delivers and drains until nothing runs. Rebuilding a node ([newPhone],
 * [newWatch]) keeps its prefs and files: a killed process.
 */
class WearRig(vararg val watchNames: String, val tag: String = "rig${counter++}") {
    val ctx: Context = ApplicationProvider.getApplicationContext()
    val net = phoneAndWatches(*watchNames)
    val clock = FakeClock()
    val phoneExec = ManualExecutor()
    val execs = watchNames.associateWith { ManualExecutor() }
    val surfaces = watchNames.associateWith { FakeSurfaces() }
    val watchSecrets = watchNames.associateWith { FakeWatchSecrets() }
    val phoneSecrets = FakeSecretsSource()
    val groups = sortedSetOf<String>()
    val sources = mutableMapOf<String, MutableMap<String, SourceFetch.Cached>>()
    /** ref|group → source bytes PhoneBlobs reads (image store file, url cache, response). */
    val sourceBytes = mutableMapOf<String, ByteArray>()
    var activities: JSONObject? = null
    val notified = mutableListOf<String>()
    val logs = mutableListOf<String>()
    val budget = mutableMapOf<String, Long>()
    var phoneLink: WearLink = net.link("phone")

    private var ids = 0
    lateinit var phone: PhoneMirror
    val watches = mutableMapOf<String, WatchMirror>()

    init {
        newPhone()
        watchNames.forEach { newWatch(it) }
        net.onRequest["phone"] = { path, bytes -> phone.answer(path, bytes).also { phoneExec.drain() }.get() }
    }

    fun prefs(node: String, group: String): SharedPreferences = ctx.getSharedPreferences("${tag}__${node}__$group", Context.MODE_PRIVATE)
    fun meta(node: String): SharedPreferences = ctx.getSharedPreferences("${tag}__${node}__meta", Context.MODE_PRIVATE)
    fun blobDir(node: String) = File(ctx.filesDir, "$tag-$node-blobs")
    /** The watch's `noBackupFilesDir` part: deleting it is a reinstall (Auto Backup restores prefs only). */
    fun installDir(node: String) = File(ctx.filesDir, "$tag-$node-install")

    fun newPhone(link: WearLink = phoneLink) {
        phoneLink = link
        phone = PhoneMirror(
            link, { g -> groups.add(g); prefs("phone", g) }, { groups.toList() }, { g -> sources[g].orEmpty() },
            PhoneBlobs { ref, g -> sourceBytes["$ref|$g"] }, phoneSecrets, { activities }, phoneExec, clock::now,
            { notified += it }, { logs += "phone: $it" },
        )
        net.onData["phone"] = { items -> phone.receive(items) }
        net.onCapability["phone"] = { phone.mirror() }
    }

    fun newWatch(name: String) {
        val w = WatchMirror(
            net.link(name), { g -> prefs(name, g) }, meta(name), BlobStore(blobDir(name), budget[name] ?: 4L * 1024 * 1024),
            installDir(name), watchSecrets.getValue(name), surfaces.getValue(name), execs.getValue(name), clock::now,
            { "$name-${++ids}" }, { logs += "$name: $it" },
        )
        watches[name] = w
        net.onData[name] = { items -> w.receive(items) }
        net.onCapability[name] = { w.start() }
    }

    /** [name]'s mirror is [w] (one the watch runtime built over `net.link(name)` and `execs[name]`). */
    fun useWatch(name: String, w: WatchMirror) {
        watches[name] = w
        net.onData[name] = { items -> w.receive(items) }
        net.onCapability[name] = { w.start() }
    }

    fun watch(name: String = watchNames.first()) = watches.getValue(name)

    /** Deliver and drain every node until quiet. */
    fun settle() {
        repeat(200) {
            val ran = net.deliver() + phoneExec.drain() + execs.values.sumOf { it.drain() }
            if (ran == 0) return
        }
        error("did not settle")
    }

    fun write(group: String, vararg kv: Pair<String, String?>) {
        groups.add(group)
        WidgetStoreKeys.updateLocked(prefs("phone", group)) { m ->
            kv.forEach { (k, v) -> m.putText(k, v) }
            true
        }
        phone.mirror()
    }

    /** A node's group store with every value as plain text (stored as envelopes, ADR 0015). */
    fun store(node: String, group: String): Map<String, String> =
        prefs(node, group).all.mapNotNull { (k, v) -> WidgetCodec.readable(v as? String)?.let { k to it } }.toMap()

    fun pending(group: String): List<JSONObject> =
        WireJson.list(WireJson.arr(store("phone", group)[WidgetStoreKeys.PENDING_ACTIONS])).map { it as JSONObject }

    fun tap(watch: String, p: Placement, tap: JSONObject) = watch(watch).tap(p, tap)

    fun mirrored(node: String, group: String, key: String): String? = store(node, group)[key]

    companion object {
        var counter = 0
        fun toggle(key: String) = JSONObject().put("set", JSONObject().put(key, "\$toggle"))
    }

    fun epoch(group: String) = store("phone", group)[WearWire.EPOCH]
}
