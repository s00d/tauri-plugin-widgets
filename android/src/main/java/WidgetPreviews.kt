package git.s00d.widgets

import android.content.Context
import android.os.Build
import android.util.Log
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import kotlinx.coroutines.runBlocking
import java.util.concurrent.TimeUnit

/** Android 15+ picker previews (`setWidgetPreviews`), gated by [PreviewFingerprint]. */
internal object WidgetPreviews {
    const val WORK = "tauri-widget-previews"

    /**
     * Publish when the preview's shape changed and the gap allows; else one trailing attempt
     * is queued. [fromWorker]: called by that attempt (run early, e.g. forced), which queues
     * its successor after itself (REPLACE would cancel itself).
     */
    fun publish(context: Context, fromWorker: Boolean = false): Boolean {
        if (Build.VERSION.SDK_INT < 35) return false
        val policy = if (fromWorker) ExistingWorkPolicy.APPEND_OR_REPLACE else ExistingWorkPolicy.REPLACE
        return PreviewFingerprint.publishIfChanged(context, defer = { schedule(context, it, policy) }) {
            runCatching {
                // The picker's per-size entries (the generic one is hidden from the picker).
                every(WidgetReceivers.ALL.drop(1)) {
                    runBlocking { GlanceAppWidgetManager(context).setWidgetPreviews(it.kotlin) } ==
                        GlanceAppWidgetManager.SET_WIDGET_PREVIEWS_RESULT_SUCCESS
                }
            }.onFailure { Log.w(TAG, "setWidgetPreviews failed ${it.message}") }.getOrDefault(false)
        }
    }

    /** [set] on every item, then whether all succeeded: one failed size does not skip the rest. */
    internal fun <T> every(items: List<T>, set: (T) -> Boolean): Boolean = items.map(set).all { it }

    /**
     * REPLACE: changes inside the gap share one queued attempt at its end (the delay is to the
     * gap's end, so a replacement keeps the time), and a change made while an attempt runs
     * still gets one after it (KEEP counted the running attempt as the queued one and dropped it).
     */
    private fun schedule(context: Context, delayMs: Long, policy: ExistingWorkPolicy) {
        val work = OneTimeWorkRequestBuilder<PreviewPublishWorker>()
            .setInitialDelay(delayMs + 1_000L, TimeUnit.MILLISECONDS)
            .build()
        runCatching { WorkManager.getInstance(context).enqueueUniqueWork(WORK, policy, work) }
            .onFailure { Log.w(TAG, "preview publish not queued: ${it.message}") }
    }
}

/** The trailing attempt of a preview change made inside [PreviewFingerprint.GAP_MS]. */
class PreviewPublishWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        WidgetPreviews.publish(applicationContext, fromWorker = true)
        return Result.success()
    }
}
