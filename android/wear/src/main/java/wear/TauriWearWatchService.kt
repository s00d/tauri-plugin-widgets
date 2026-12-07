package git.s00d.widgets.wear

import com.google.android.gms.wearable.CapabilityInfo
import com.google.android.gms.wearable.DataEventBuffer
import com.google.android.gms.wearable.WearableListenerService
import java.util.concurrent.TimeUnit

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
        WatchRuntime.get(this)?.mirror?.receive(items)?.get(WAIT_S, TimeUnit.SECONDS)
    }

    /** The phone app appeared or came back in reach: read the mirror, pull what is missing, send the outbox. */
    override fun onCapabilityChanged(info: CapabilityInfo) {
        WatchRuntime.get(this)?.mirror?.start()?.get(WAIT_S, TimeUnit.SECONDS)
    }

    private companion object {
        const val WAIT_S = 30L
    }
}
