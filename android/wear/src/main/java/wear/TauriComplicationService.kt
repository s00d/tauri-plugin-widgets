package git.s00d.widgets.wear

import android.content.ComponentName
import android.content.pm.PackageManager
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.LongTextComplicationData
import androidx.wear.watchface.complications.data.PlainComplicationText
import androidx.wear.watchface.complications.data.RangedValueComplicationData
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationRequest

/**
 * The Tauri widgets complication data source (ADR 0014 §5.3): [ComplicationSurface] of
 * [WatchRuntime]. Push only (`UPDATE_PERIOD_SECONDS` 0): the runtime asks for updates when the
 * mirror changes. The placement picker is its config activity; meta-data `tauri_widget_id`
 * (+ group, instance) names the default placement.
 */
open class TauriComplicationService : ComplicationDataSourceService() {
    override fun onComplicationRequest(request: ComplicationRequest, listener: ComplicationRequestListener) {
        val surface = WatchRuntime.get(this)?.complication
        listener.onComplicationData(surface?.request(request.complicationInstanceId, request.complicationType, default()))
    }

    override fun onComplicationDeactivated(complicationInstanceId: Int) {
        WatchRuntime.get(this)?.complication?.deactivated(complicationInstanceId)
    }

    override fun getPreviewData(type: ComplicationType): ComplicationData? {
        val text = PlainComplicationText.Builder("72°").build()
        val description = PlainComplicationText.Builder("Widget").build()
        return when (type) {
            ComplicationType.SHORT_TEXT -> ShortTextComplicationData.Builder(text, description).build()
            ComplicationType.LONG_TEXT -> LongTextComplicationData.Builder(PlainComplicationText.Builder("Widget 72°").build(), description).build()
            ComplicationType.RANGED_VALUE -> RangedValueComplicationData.Builder(0.6f, 0f, 1f, description).setText(text).build()
            else -> null
        }
    }

    /** The placement of this service's meta-data (as [TauriTileService]), or null. */
    private fun default(): Placement? {
        val meta = runCatching {
            @Suppress("DEPRECATION")
            packageManager.getServiceInfo(ComponentName(this, javaClass), PackageManager.GET_META_DATA).metaData
        }.getOrNull() ?: return null
        val id = meta.getString(TauriTileService.META_WIDGET_ID)?.takeIf { it.isNotEmpty() } ?: return null
        val runtime = WatchRuntime.get(this) ?: return null
        val group = meta.getString(TauriTileService.META_GROUP)?.takeIf { it.isNotEmpty() }
            ?: runtime.mirror.placements().firstOrNull { it.widgetId == id }?.group ?: return null
        return Placement(group, id, meta.getString(TauriTileService.META_INSTANCE)?.takeIf { it.isNotEmpty() })
    }
}
