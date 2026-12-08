package git.s00d.widgets

import android.content.Context
import android.util.Log
import androidx.glance.appwidget.updateAll
import androidx.work.BackoffPolicy
import androidx.work.Constraints
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.NetworkType
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.util.concurrent.TimeUnit
import org.json.JSONObject

/**
 * `source` fetch for a placement: at most once per `refreshMinutes`, response cached in
 * its own prefs file (never in the shared config map, so a fetch cannot overwrite a newer
 * config the app wrote). The request runs in WorkManager ([WidgetSourceWorker]: network
 * constraint, exponential backoff), never inside a render.
 */
internal object WidgetSource {
    /** Retries (with backoff) before an attempt counts as failed until the next refresh. */
    internal const val MAX_RETRIES = 3

    internal fun workName(group: String, scopedId: String) = "tauri-widget-source:$group:$scopedId"

    /**
     * Cached data and the last attempt time; when a fetch is due, queue it (unique per
     * placement, so redraws never stack requests). The worker redraws widgets when done.
     */
    fun enqueueIfDue(context: Context, configRaw: String?, group: String, widgetId: String, instance: String?): Pair<Any?, Long?> {
        val scopedId = WidgetStoreKeys.scopedId(widgetId, instance)
        val cache = SourceFetch.read(context, scopedId)
        val cached = cache.data to cache.attempt
        val config = Resolve.json(configRaw) as? JSONObject ?: return cached
        val req = Resolve.sourceRequest(config, SourceFetch.requestContext(context, instance)) ?: return cached
        if (!SourceFetch.isDue(cache.attempt, System.currentTimeMillis(), req.refreshMinutes)) return cached
        enqueue(context, group, widgetId, instance, ExistingWorkPolicy.KEEP)
        return cached
    }

    private fun enqueue(context: Context, group: String, widgetId: String, instance: String?, policy: ExistingWorkPolicy) {
        val scopedId = WidgetStoreKeys.scopedId(widgetId, instance)
        val work = OneTimeWorkRequestBuilder<WidgetSourceWorker>()
            .setConstraints(Constraints.Builder().setRequiredNetworkType(NetworkType.CONNECTED).build())
            .setBackoffCriteria(BackoffPolicy.EXPONENTIAL, 30, TimeUnit.SECONDS)
            .setInputData(
                workDataOf("group" to group, "widgetId" to widgetId, "instance" to instance),
            )
            .build()
        runCatching {
            WorkManager.getInstance(context).enqueueUniqueWork(workName(group, scopedId), policy, work)
        }.onFailure { Log.w(TAG, "source fetch not queued for $scopedId: ${it.message}") }
    }

    /**
     * `refresh: "source"` tap: unless the placement was fetched (or tried) within the last
     * minute, its cache is made due (response kept) and a fetch replaces any queued one. Not
     * expedited (below API 31 that needs a foreground notification); runs when the network
     * allows. Returns whether it queued one.
     */
    fun refresh(context: Context, group: String, widgetId: String, instance: String?, now: Long = System.currentTimeMillis()): Boolean {
        if (!SourceFetch.markStale(context, WidgetStoreKeys.scopedId(widgetId, instance), now)) return false
        enqueue(context, group, widgetId, instance, ExistingWorkPolicy.REPLACE)
        return true
    }

    /**
     * The app's `refreshWidgetSource`: the tap's path ([refresh], same one-minute throttle)
     * for each of [instances] (one placement, or every placement of the widget; `null` is the
     * widget's shared config). Answers like desktop: `started` if any fetch was queued, else
     * the first placement's `throttled` | `no-source` | `secret-missing` | `secret-host-not-allowed`.
     */
    fun refreshNow(context: Context, group: String, widgetId: String, instances: List<String?>, now: Long = System.currentTimeMillis()): String {
        val prefs = context.getSharedPreferences(group, Context.MODE_PRIVATE)
        val outcomes = instances.ifEmpty { listOf(null) }.map { instance ->
            val config = WidgetStoreKeys.lookupKeys(WidgetStoreKeys.CONFIG_PREFIX, widgetId, instance)
                .firstNotNullOfOrNull { WidgetStoreKeys.read(prefs, it) }
                ?.let { Resolve.json(it) as? JSONObject }
            val filled = config?.let { Secrets.request(it, SourceFetch.requestContext(context, instance), Secrets.hosts(context)) { n -> Secrets.get(context, group, n) } }
            when (filled) {
                null, Secrets.Filled.NoRequest -> "no-source"
                is Secrets.Filled.SecretMissing -> "secret-missing"
                is Secrets.Filled.SecretHostNotAllowed -> "secret-host-not-allowed"
                else -> if (refresh(context, group, widgetId, instance, now)) "started" else "throttled"
            }
        }
        return outcomes.firstOrNull { it == "started" } ?: outcomes.first()
    }

    /**
     * Secret [name] of [group] was stored or deleted: every placement with a cached entry
     * whose config (its own, else the widget's) names it in a `source.headers` value is made
     * due, unthrottled, and its fetch replaces any queued one (after a delete it records
     * `secret-missing`, cache kept). Same rule as desktop. Returns those placements.
     */
    fun secretChanged(context: Context, group: String, name: String): List<String> {
        val prefs = context.getSharedPreferences(group, Context.MODE_PRIVATE)
        val changed = SourceFetch.scopedIds(context).filter { scopedId ->
            val widgetId = scopedId.substringBefore('#')
            val instance = scopedId.substringAfter('#', "").ifEmpty { null }
            val config = WidgetStoreKeys.lookupKeys(WidgetStoreKeys.CONFIG_PREFIX, widgetId, instance)
                .firstNotNullOfOrNull { WidgetStoreKeys.read(prefs, it) }
                ?.let { Resolve.json(it) as? JSONObject }
            config != null && SourceFetch.namesSecret(config, name)
        }
        for (scopedId in changed) {
            SourceFetch.markStale(context, scopedId, System.currentTimeMillis(), throttle = false)
            enqueue(context, group, scopedId.substringBefore('#'), scopedId.substringAfter('#', "").ifEmpty { null },
                ExistingWorkPolicy.REPLACE)
        }
        return changed
    }

}

/** One `source` request for one placement; redraws Tauri widgets after a new response. */
class WidgetSourceWorker(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val group = inputData.getString("group") ?: return Result.failure()
        val widgetId = inputData.getString("widgetId") ?: return Result.failure()
        val instance = inputData.getString("instance")
        val ctx = applicationContext
        val scopedId = WidgetStoreKeys.scopedId(widgetId, instance)
        val prefs = ctx.getSharedPreferences(group, Context.MODE_PRIVATE)
        val configRaw = WidgetStoreKeys.lookupKeys(WidgetStoreKeys.CONFIG_PREFIX, widgetId, instance)
            .firstNotNullOfOrNull { WidgetStoreKeys.read(prefs, it) }
        val config = Resolve.json(configRaw) as? JSONObject ?: return Result.success()
        val filled = Secrets.request(config, SourceFetch.requestContext(ctx, instance), Secrets.hosts(ctx)) {
            Secrets.get(ctx, group, it)
        }
        if (filled is Secrets.Filled.SecretMissing || filled is Secrets.Filled.SecretHostNotAllowed) {
            val kind = if (filled is Secrets.Filled.SecretMissing) "secret-missing" else "secret-host-not-allowed"
            SourceFetch.recordError(ctx, scopedId, kind)
            SourceFetch.recordFailure(ctx, scopedId, System.currentTimeMillis())
            return Result.success()
        }
        val (req, withSecret) = (filled as? Secrets.Filled.Request) ?: return Result.success()
        SourceFetch.stampAttempt(ctx, scopedId, System.currentTimeMillis())
        val text = runCatching { SourceFetch.get(req, followRedirects = !withSecret) }.getOrNull()
        if (text == null || Resolve.json(text) == null) {
            if (runAttemptCount < WidgetSource.MAX_RETRIES) return Result.retry()
            Log.w(TAG, "source fetch failed for $scopedId; keeping cache")
            SourceFetch.recordError(ctx, scopedId, "fetch-failed")
            SourceFetch.recordFailure(ctx, scopedId, System.currentTimeMillis())
            return Result.failure()
        }
        SourceFetch.write(ctx, scopedId, text, System.currentTimeMillis())
        // updateAll alone leaves a running session on its old composition: bump the state nonce.
        runCatching { bumpWidgetNonces(ctx); TauriGlanceWidget().updateAll(ctx) }
        return Result.success()
    }
}
