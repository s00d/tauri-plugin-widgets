package git.s00d.widgets

import android.util.Log

/**
 * Widget redraws (Glance state sync, nonce bumps, `update` / `updateAll`) off the plugin's
 * command queue: a command returns once the store write is done, not after the launcher's
 * recompositions (8 of 55-200 ms each on a slow phone held the next commands that long).
 *
 * Coalesced by key: a redraw requested again before it ran runs once, with the latest work,
 * at the position of its last request (so a reload requested after a sync runs after it).
 */
internal object WidgetRedraw {
    private const val TAG = "WidgetRedraw"

    /** Where the redraws run; tests hold them in a queue to see what a command left pending. */
    @Volatile
    internal var executor: java.util.concurrent.Executor = java.util.concurrent.Executors.newSingleThreadExecutor()

    private val pending = LinkedHashMap<String, () -> Unit>()
    private var scheduled = false

    fun request(key: String, work: () -> Unit) {
        synchronized(pending) {
            pending.remove(key)
            pending[key] = work
            if (scheduled) return
            scheduled = true
        }
        executor.execute(::drain)
    }

    /** One job at a time from the head: a key requested again while an earlier job runs
     *  replaces its queued work instead of running a stale copy first. */
    private fun drain() {
        while (true) {
            val (key, work) = synchronized(pending) {
                val head = pending.entries.firstOrNull()
                if (head == null) {
                    scheduled = false
                    return
                }
                pending.remove(head.key)
                head.key to head.value
            }
            runCatching(work).onFailure { Log.e(TAG, "redraw $key failed ${it.message}", it) }
        }
    }
}
