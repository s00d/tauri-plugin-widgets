package git.s00d.widgets.wear

import com.google.android.gms.wearable.CapabilityInfo
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.WearableListenerService

/**
 * Data Layer events for the watch mirror, also with the watch app closed (GMS starts the
 * process): mirror and blob items, and the phone app appearing. Callbacks run on a background
 * thread; each waits for the mirror's executor (the bound only limits a failure).
 */
class TauriWearWatchService : WearableListenerService() {
    override fun onDataChanged(events: DataEventBuffer) {
        received(GmsWearLink.items(events))
    }

    /** The frozen items of [onDataChanged]. */
    fun received(items: List<WearItem>) {
        awaitQuietly(WatchRuntime.get(this)?.mirror?.receive(items), WAIT_S, "watch receive", ::log)
    }

    /** The phone app appeared or came back in reach: read the mirror, pull what is missing, send the outbox. */
    override fun onCapabilityChanged(info: CapabilityInfo) {
        awaitQuietly(WatchRuntime.get(this)?.mirror?.start(), WAIT_S, "watch start", ::log)
    }

    private fun log(s: String) {
        android.util.Log.w(PhoneMirror.TAG, s)
    }

    private companion object {
        const val WAIT_S = 30L
    }
}
