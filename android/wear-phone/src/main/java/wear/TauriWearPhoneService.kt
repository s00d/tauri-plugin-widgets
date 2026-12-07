package git.s00d.widgets.wear

import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import com.google.android.gms.wearable.CapabilityInfo
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.WearableListenerService

/**
 * Data Layer events for the phone mirror, also with the app closed (GMS starts the process).
 * Callbacks run on a background thread; each waits for the mirror's executor (the bound only
 * limits a failure).
 */
class TauriWearPhoneService : WearableListenerService() {
    override fun onDataChanged(events: DataEventBuffer) {
        received(GmsWearLink.items(events))
    }

    /** The frozen items of [onDataChanged]: watch outboxes are applied to `pending_actions`. */
    fun received(items: List<WearItem>) {
        awaitQuietly(PhoneRuntime.get(this)?.receive(items), WAIT_S, "phone receive", ::log)
    }

    /** Outbox and secrets requests of the watch: the reply is the context after the write / the secrets answer. */
    override fun onRequest(nodeId: String, path: String, request: ByteArray): Task<ByteArray>? {
        if (!path.startsWith(WearWire.PATH_PREFIX)) return null
        val mirror = PhoneRuntime.get(this) ?: return Tasks.forResult(ByteArray(0))
        return try {
            Tasks.forResult(mirror.answer(path, request).get(WAIT_S, java.util.concurrent.TimeUnit.SECONDS))
        } catch (e: Exception) {
            log("phone request $path failed: $e")
            Tasks.forException(e)
        }
    }

    /** A watch app appeared or came back in reach: send the context again. */
    override fun onCapabilityChanged(info: CapabilityInfo) {
        awaitQuietly(PhoneRuntime.get(this)?.start(), WAIT_S, "phone start", ::log)
    }

    private fun log(s: String) {
        android.util.Log.w(PhoneMirror.TAG, s)
    }

    private companion object {
        const val WAIT_S = 30L
    }
}
