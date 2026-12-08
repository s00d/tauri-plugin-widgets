package git.s00d.widgets.wear

import android.content.Context
import android.util.Log
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import git.s00d.widgets.Http
import git.s00d.widgets.UrlHttp
import java.util.concurrent.TimeUnit

/**
 * One `source` request of one watch placement ([WatchSource.fetch]): network constraint,
 * exponential backoff, unique per placement (a due placement queues at most one). Done →
 * [fetched] (the surfaces redraw). Over Wi-Fi / LTE on its own; through the phone while one is
 * connected (the system proxies it).
 */
class WearSourceWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val p = inputData.getString(KEY_PLACEMENT)?.let(Placement::parse) ?: return Result.failure()
        val ctx = applicationContext
        val map = ctx.getSharedPreferences(p.group, Context.MODE_PRIVATE).all
            .mapNotNull { (k, v) -> (v as? String)?.let { k to it } }.toMap()
        val final = runAttemptCount >= MAX_RETRIES
        return when (val outcome = WatchSource.fetch(ctx, p, map, http, System.currentTimeMillis(), final)) {
            "ok" -> {
                fetched(ctx, p)
                Result.success()
            }
            "fetch-failed" -> if (final) {
                Log.w(PhoneMirror.TAG, "source fetch failed for ${p.key()}; keeping cache")
                Result.failure()
            } else {
                Result.retry()
            }
            else -> {
                Log.i(PhoneMirror.TAG, "source not fetched for ${p.key()}: $outcome")
                Result.success()
            }
        }
    }

    companion object {
        const val KEY_PLACEMENT = "placement"
        /** Retries (with backoff) before an attempt counts as failed until the next refresh. */
        const val MAX_RETRIES = 3

        /** The request seam (a fake server in tests). */
        @Volatile var http: Http = UrlHttp

        /** After a new response: the watch surfaces redraw (a seam for tests). Works in a fresh
         *  process too, where WorkManager may run this worker before any watch runtime started. */
        @Volatile var fetched: (Context, Placement) -> Unit = { c, _ -> WatchRuntime.changed(c) }

        private fun workName(p: Placement) = "tauri-wear-source:${p.key()}"

        /** Queue a fetch of [p]; [replace] drops a queued one (a forced refresh). */
        fun enqueue(ctx: Context, p: Placement, replace: Boolean = false) {
            val work = OneTimeWorkRequestBuilder<WearSourceWorker>()
                .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
                .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
                .setInputData(workDataOf(KEY_PLACEMENT to p.key()))
                .build()
            val policy = if (replace) ExistingWorkPolicy.REPLACE else ExistingWorkPolicy.KEEP
            runCatching { WorkManager.getInstance(ctx).enqueueUniqueWork(workName(p), policy, work) }
                .onFailure { Log.w(PhoneMirror.TAG, "source fetch not queued for ${p.key()}: ${it.message}") }
        }

        /** Queue every due placement of [maps] (after a context apply and on each surface request). */
        fun enqueueDue(ctx: Context, maps: Map<String, Map<String, String>>, now: Long = System.currentTimeMillis()) {
            WatchSource.duePlacements(ctx, maps, now).forEach { enqueue(ctx, it) }
        }
    }
}
