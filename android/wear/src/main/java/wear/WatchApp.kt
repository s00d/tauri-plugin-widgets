package git.s00d.widgets.wear

import android.content.Context
import android.content.Intent

/** The watch app's activities and their intent extras, named by the tile and complication surfaces. */
object WatchApp {
    const val WATCH_ACTIVITY = "git.s00d.widgets.wear.TauriWatchActivity"
    const val PICKER_ACTIVITY = "git.s00d.widgets.wear.PlacementPickerActivity"
    /** Picker: which surface (`tile`, `complication`) and its instance id. */
    const val EXTRA_SURFACE = "surface"
    const val EXTRA_ID = "id"
    /** Watch app: the placement key to show. */
    const val EXTRA_PLACEMENT = "placement"

    /** The watch app opened at [p]. */
    fun open(ctx: Context, p: Placement): Intent = Intent().setClassName(ctx.packageName, WATCH_ACTIVITY)
        .putExtra(EXTRA_PLACEMENT, p.key()).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
}
