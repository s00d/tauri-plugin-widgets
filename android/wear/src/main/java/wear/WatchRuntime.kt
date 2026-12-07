package git.s00d.widgets.wear

import android.content.ComponentName
import android.content.Context
import android.content.Intent
import androidx.wear.tiles.TileService
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceUpdateRequester
import com.google.android.gms.common.ConnectionResult
import com.google.android.gms.common.GoogleApiAvailability
import git.s00d.widgets.Secrets
import git.s00d.widgets.WidgetStoreKeys
import git.s00d.widgets.WireLimits
import org.json.JSONObject
import java.io.File
import java.util.concurrent.Executor
import java.util.concurrent.Executors

/**
 * The watch's one [WatchMirror] and the surfaces over it (ADR 0014 §2): built on first use
 * (a tile request, a Data Layer event) over [GmsWearLink]; a mirror change asks every tile of
 * the app for an update, and a fetched `source` does the same.
 */
object WatchRuntime {
    class Running(
        val mirror: WatchMirror,
        val tile: TileSurface,
        val complication: ComplicationSurface,
        val blobs: BlobStore,
        /** The surfaces' clock (a fake in tests). */
        val now: () -> Long,
    )

    @Volatile private var running: Running? = null

    /** Open watch app screens: called (on the mirror's thread) after each store change. */
    private val screens = java.util.concurrent.CopyOnWriteArraySet<() -> Unit>()

    /** A screen redraws on store changes until [unwatch]. */
    fun watch(listener: () -> Unit) {
        screens += listener
    }

    fun unwatch(listener: () -> Unit) {
        screens -= listener
    }

    /** How a tile service is asked for an update (a recorder in tests). */
    @Volatile var updater: (Context, Class<out TileService>) -> Unit = { c, k -> TileService.getUpdater(c).requestUpdate(k) }

    /** How a complication data source is asked to update all its slots (a recorder in tests). */
    @Volatile var complicationUpdater: (Context, ComponentName) -> Unit =
        { c, k -> ComplicationDataSourceUpdateRequester.create(c, k).requestUpdateAll() }

    /** The running mirror and surfaces; null without Google Play services (no Data Layer). */
    @Synchronized
    fun get(context: Context): Running? {
        running?.let { return it }
        val ctx = context.applicationContext
        val gms = GoogleApiAvailability.getInstance().isGooglePlayServicesAvailable(ctx)
        if (gms != ConnectionResult.SUCCESS) {
            android.util.Log.i(PhoneMirror.TAG, "no Google Play services ($gms): Wear OS mirror off")
            return null
        }
        return start(ctx, GmsWearLink(ctx), Executors.newSingleThreadExecutor { r -> Thread(r, "tauri-wear-watch") })
    }

    /** Starts over [link] (the real one, or a fake in tests), replacing any running one. */
    @Synchronized
    fun start(
        context: Context,
        link: WearLink,
        executor: Executor,
        now: () -> Long = System::currentTimeMillis,
        log: (String) -> Unit = { android.util.Log.i(PhoneMirror.TAG, it) },
    ): Running {
        running = null
        val ctx = context.applicationContext
        val blobs = BlobStore(File(ctx.filesDir, BLOB_DIR), WireLimits.WATCH_BLOB_BUDGET.toLong())
        val mirror = WatchMirror(
            link, { g -> WidgetStoreKeys.prefs(ctx, g) }, ctx.getSharedPreferences(WatchMirror.META_PREFS, Context.MODE_PRIVATE),
            blobs, File(ctx.noBackupFilesDir, INSTALL_DIR), StoreSecrets(ctx), Redraw(ctx), executor, now, log = log,
        )
        val r = Running(mirror, TileSurface(ctx, mirror, blobs, now, log), ComplicationSurface(ctx, mirror, blobs, now, log), blobs, now)
        running = r
        WearSourceWorker.fetched = { c, _ -> changed(c) }
        WatchActivities.excludeBridged(ctx)
        mirror.start()
        return r
    }

    /** Asks every tile service and complication data source of this app for new data (the system throttles). */
    fun requestAll(context: Context) {
        tileServices(context).forEach { updater(context, it) }
        complicationServices(context).forEach { complicationUpdater(context, it) }
    }

    /** `TauriComplicationService` and the app's other data sources, from the manifest. */
    fun complicationServices(context: Context): List<ComponentName> {
        val intent = Intent(ComplicationDataSourceService.ACTION_COMPLICATION_UPDATE_REQUEST).setPackage(context.packageName)
        @Suppress("DEPRECATION")
        val found = context.packageManager.queryIntentServices(intent, 0)
        return found.map { ComponentName(it.serviceInfo.packageName, it.serviceInfo.name) }.distinct()
    }

    /** `TauriTileService` and the subclasses the app declares (`--tiles N`), from the manifest. */
    fun tileServices(context: Context): List<Class<out TileService>> {
        val intent = Intent(TileService.ACTION_BIND_TILE_PROVIDER).setPackage(context.packageName)
        @Suppress("DEPRECATION")
        val found = context.packageManager.queryIntentServices(intent, 0)
        return found.mapNotNull { info ->
            runCatching { Class.forName(info.serviceInfo.name).asSubclass(TileService::class.java) }.getOrNull()
        }.distinct()
    }

    /** Store or fetched data changed: tiles, complications and open screens redraw. */
    private fun changed(ctx: Context) {
        requestAll(ctx)
        screens.forEach { it() }
    }

    private class Redraw(private val ctx: Context) : WatchMirror.Surfaces {
        override fun redraw(groups: Set<String>) {
            changed(ctx)
        }

        override fun activities(snapshot: Map<String, JSONObject>) {
            WatchActivities.show(ctx, snapshot)
        }

        override fun secretsChanged(group: String, names: Set<String>) {
            val map = ctx.getSharedPreferences(group, Context.MODE_PRIVATE).all
                .mapNotNull { (k, v) -> (v as? String)?.let { k to it } }.toMap()
            WatchSource.secretsChanged(ctx, group, map, names, System.currentTimeMillis())
                .forEach { WearSourceWorker.enqueue(ctx, it, replace = true) }
        }
    }

    /** The watch's secrets in core [Secrets] (Android Keystore); the phone's `secretHosts` are
     *  app-wide, kept apart from the install-stamped list ([Secrets.setMirroredHosts]). */
    internal class StoreSecrets(private val ctx: Context) : WatchSecrets {
        override fun get(group: String, name: String) = Secrets.get(ctx, group, name)
        override fun hosts(group: String) = Secrets.mirroredHosts(ctx)
        override fun replace(group: String, values: Map<String, String>, hosts: List<String>) {
            (Secrets.names(ctx, group) - values.keys).forEach { Secrets.delete(ctx, group, it) }
            values.forEach { (k, v) -> if (Secrets.get(ctx, group, k) != v) Secrets.put(ctx, group, k, v) }
            Secrets.setMirroredHosts(ctx, hosts)
        }

        override fun clear(group: String) {
            Secrets.names(ctx, group).forEach { Secrets.delete(ctx, group, it) }
        }
    }

    private const val BLOB_DIR = "tauri-wear-blobs"
    /** Under `noBackupFilesDir`: the outbox ids this install made. */
    private const val INSTALL_DIR = "tauri-wear-install"
}
