package git.s00d.widgets.wear

import org.json.JSONObject

/** A Data Layer item: its source [node], [path], payload [bytes] (field `c`) and asset digests by name. */
data class WearItem(val node: String, val path: String, val bytes: ByteArray?, val assets: Map<String, String>) {
    override fun equals(other: Any?): Boolean = other is WearItem && node == other.node && path == other.path &&
        bytes.contentEquals(other.bytes) && assets == other.assets

    override fun hashCode(): Int = (node + path).hashCode() * 31 + (bytes?.contentHashCode() ?: 0) + assets.hashCode()
}

/** A Data Layer failure: `payloadTooLarge`, `unavailable` or `failed`. */
class WearLinkError(val kind: String, message: String) : Exception(message)

/**
 * The Wearable Data Layer as the mirror owners use it (ADR 0014 §4): the test seam.
 * `GmsWearLink` is the real one, `FakeWearNetwork` the tests'. Every call blocks; callers run
 * on their owner's executor, never the main thread.
 */
interface WearLink {
    fun available(): Boolean
    /** Urgent put of [path] (one item per node and path); [assets] by name. */
    fun put(path: String, bytes: ByteArray?, assets: Map<String, ByteArray> = emptyMap())
    fun delete(path: String)
    /**
     * Items of every node at [path]: a path ending in `/` gives the items under it, any other
     * path the items at exactly that path (GMS `FILTER_PREFIX` matches descendants only, not
     * the item at the path itself: measured on the emulators, wear-e2e S1).
     */
    fun items(path: String): List<WearItem>
    /** An asset of [item], read fully; null when gone. */
    fun asset(item: WearItem, name: String): ByteArray?
    /** A request to the first reachable node with [capability]; null when none answers. */
    fun request(capability: String, path: String, bytes: ByteArray): ByteArray?
    /** Reachable nodes with [capability]. */
    fun nodes(capability: String): List<String>
    /** Connected nodes. */
    fun connected(): List<String>
}

/** The plugin ↔ opt-in module bridge (ADR 0014 §2): set by the plugin and the phone initializer. */
object WearHooks {
    /** The plugin's live WebView drains a group's queue (`widget-action-pending`); null without one. */
    @Volatile var pendingActions: ((group: String) -> Unit)? = null
    /** `getWatchStatus` of the Wear OS phone module; null when the module is not in the app. */
    @Volatile var status: (() -> JSONObject)? = null
}

/**
 * A listener service callback waiting for its mirror work: up to [seconds]; a timeout, a failure
 * of the work or an interrupt is logged with [what], never thrown (GMS would only log a crash of
 * its binder thread). True when the work finished.
 */
fun awaitQuietly(future: java.util.concurrent.Future<*>?, seconds: Long, what: String, log: (String) -> Unit): Boolean {
    future ?: return false
    return try {
        future.get(seconds, java.util.concurrent.TimeUnit.SECONDS)
        true
    } catch (e: java.util.concurrent.TimeoutException) {
        log("$what: not done after ${seconds}s")
        false
    } catch (e: java.util.concurrent.ExecutionException) {
        log("$what failed: ${e.cause ?: e}")
        false
    } catch (e: InterruptedException) {
        Thread.currentThread().interrupt()
        log("$what: interrupted")
        false
    }
}
