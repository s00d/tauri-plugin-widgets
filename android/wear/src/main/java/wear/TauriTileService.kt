package git.s00d.widgets.wear

import android.content.ComponentName
import android.content.pm.PackageManager
import androidx.concurrent.futures.CallbackToFutureAdapter
import androidx.wear.protolayout.LayoutElementBuilders
import androidx.wear.protolayout.ResourceBuilders
import androidx.wear.protolayout.TimelineBuilders
import androidx.wear.tiles.EventBuilders
import androidx.wear.tiles.RequestBuilders
import androidx.wear.tiles.TileBuilders
import androidx.wear.tiles.TileService
import com.google.common.util.concurrent.ListenableFuture

/**
 * The Tauri widgets tile (ADR 0014 §5.2): [TileSurface] of [WatchRuntime] per tile instance.
 * The carousel offers a tile service once (wear-e2e S10), so more tiles are more services:
 * [TauriTileService2] to [TauriTileService5], declared by the app (`init-android --wear
 * --tiles N`), not by this library. A service's meta-data `tauri_widget_id` (+ `tauri_widget_group`, `tauri_widget_instance`)
 * names the placement a new tile draws instead of the picker.
 */
open class TauriTileService : TileService() {
    override fun onTileRequest(requestParams: RequestBuilders.TileRequest): ListenableFuture<TileBuilders.Tile> = now {
        val (w, h) = size(requestParams.deviceConfiguration.screenWidthDp, requestParams.deviceConfiguration.screenHeightDp)
        val surface = WatchRuntime.get(this)?.tile
        val frame = surface?.request(requestParams.tileId, requestParams.currentState.lastClickableId, w, h, default())
        if (frame == null) {
            val text = LayoutElementBuilders.Text.Builder().setText(NO_DATA_LAYER).setMaxLines(3).build()
            TileBuilders.Tile.Builder().setResourcesVersion(TileSurface.version(emptySet()))
                .setTileTimeline(TimelineBuilders.Timeline.fromLayoutElement(text)).build()
        } else {
            TileBuilders.Tile.Builder().setResourcesVersion(frame.version)
                .setTileTimeline(TimelineBuilders.Timeline.fromLayoutElement(frame.root))
                .setFreshnessIntervalMillis(frame.freshnessMs).build()
        }
    }

    override fun onTileResourcesRequest(requestParams: RequestBuilders.ResourcesRequest): ListenableFuture<ResourceBuilders.Resources> = now {
        val (w, h) = size(requestParams.deviceConfiguration.screenWidthDp, requestParams.deviceConfiguration.screenHeightDp)
        WatchRuntime.get(this)?.tile?.resources(requestParams.tileId, requestParams.version, w, h, default())
            ?: ResourceBuilders.Resources.Builder().setVersion(requestParams.version).build()
    }

    override fun onTileRemoveEvent(requestParams: EventBuilders.TileRemoveEvent) {
        WatchRuntime.get(this)?.tile?.removed(requestParams.tileId)
    }

    /** The placement of this service's meta-data, or null (the picker). */
    private fun default(): Placement? {
        val meta = runCatching {
            @Suppress("DEPRECATION")
            packageManager.getServiceInfo(ComponentName(this, javaClass), PackageManager.GET_META_DATA).metaData
        }.getOrNull() ?: return null
        val id = meta.getString(META_WIDGET_ID)?.takeIf { it.isNotEmpty() } ?: return null
        val runtime = WatchRuntime.get(this) ?: return null
        val group = meta.getString(META_GROUP)?.takeIf { it.isNotEmpty() }
            ?: runtime.mirror.placements().firstOrNull { it.widgetId == id }?.group ?: return null
        return Placement(group, id, meta.getString(META_INSTANCE)?.takeIf { it.isNotEmpty() })
    }

    private fun size(w: Int, h: Int): Pair<Float, Float> =
        (if (w > 0) w.toFloat() else DEFAULT_DP) to (if (h > 0) h.toFloat() else DEFAULT_DP)

    private fun <T> now(work: () -> T): ListenableFuture<T> =
        CallbackToFutureAdapter.getFuture { c ->
            try {
                c.set(work())
            } catch (e: Exception) {
                c.setException(e)
            }
            "tauri-tile"
        }

    companion object {
        const val META_WIDGET_ID = "tauri_widget_id"
        const val META_GROUP = "tauri_widget_group"
        const val META_INSTANCE = "tauri_widget_instance"
        const val NO_DATA_LAYER = "Needs Google Play services on the watch"
        private const val DEFAULT_DP = 227f
    }
}

/** More tile slots (`init-android --wear --tiles N`); selections stay per tile instance. */
class TauriTileService2 : TauriTileService()
class TauriTileService3 : TauriTileService()
class TauriTileService4 : TauriTileService()
class TauriTileService5 : TauriTileService()
