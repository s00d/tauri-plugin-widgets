package git.s00d.widgets.wear

import com.google.android.gms.tasks.Task
import com.google.android.gms.tasks.Tasks
import com.google.android.gms.wearable.CapabilityInfo
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.WearableListenerService
import java.util.concurrent.TimeUnit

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
        PhoneRuntime.get(this)?.receive(items)?.get(WAIT_S, TimeUnit.SECONDS)
    }

    /** Outbox and secrets requests of the watch: the reply is the context after the write / the secrets answer. */
    override fun onRequest(nodeId: String, path: String, request: ByteArray): Task<ByteArray>? {
        if (!path.startsWith(WearWire.PATH_PREFIX)) return null
        val mirror = PhoneRuntime.get(this) ?: return Tasks.forResult(ByteArray(0))
        return try {
            Tasks.forResult(mirror.answer(path, request).get(WAIT_S, TimeUnit.SECONDS))
        } catch (e: Exception) {
            Tasks.forException(e)
        }
    }

    /** A watch app appeared or came back in reach: send the context again. */
    override fun onCapabilityChanged(info: CapabilityInfo) {
        PhoneRuntime.get(this)?.start()?.get(WAIT_S, TimeUnit.SECONDS)
    }

    private companion object {
        const val WAIT_S = 30L
    }
}
