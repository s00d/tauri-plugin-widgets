package git.s00d.widgets.wear

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import java.util.concurrent.TimeUnit
import kotlin.concurrent.thread

/**
 * A complication's tap (`tauri-wear://tap/<WearTap id>`): the replica changes at once (the
 * complications and tiles redraw), then the outbox is sent before the receiver finishes.
 */
class TauriComplicationTapReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val (p, tap) = ComplicationSurface.tapId(intent.data)?.let(WearTap::decode) ?: return
        val sent = WatchRuntime.get(context)?.mirror?.tap(p, tap) ?: return
        if (sent.isDone) return
        val pending = goAsync()
        thread(name = "tauri-wear-tap") {
            runCatching { sent.get(WAIT_S, TimeUnit.SECONDS) }
            pending.finish()
        }
    }

    private companion object {
        const val WAIT_S = 20L
    }
}
