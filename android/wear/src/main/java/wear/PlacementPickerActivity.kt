package git.s00d.widgets.wear

import android.app.Activity
import android.os.Bundle
import android.util.Log
import android.util.TypedValue
import android.view.Gravity
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService

/**
 * Chooses the placement of one surface instance (ADR 0014 §5.1): a tile (extras `surface`,
 * `id` from the tile's "More…" / switch) or a complication slot (the data source's config
 * action, `EXTRA_CONFIG_COMPLICATION_ID`). Every placement of every group is listed; a pick
 * stores the selection, asks the surfaces to update and returns `RESULT_OK`.
 */
open class PlacementPickerActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(android.graphics.Color.BLACK))
        val complicationId = intent.getIntExtra(ComplicationDataSourceService.EXTRA_CONFIG_COMPLICATION_ID, Int.MIN_VALUE)
        val (surface, id) = if (complicationId != Int.MIN_VALUE) {
            ComplicationSurface.SURFACE to complicationId
        } else {
            (intent.getStringExtra(WatchApp.EXTRA_SURFACE) ?: TileSurface.SURFACE) to intent.getIntExtra(WatchApp.EXTRA_ID, Int.MIN_VALUE)
        }
        val list = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            val pad = (24 * resources.displayMetrics.density).toInt()
            setPadding(pad / 2, pad, pad / 2, pad)
        }
        setContentView(ScrollView(this).apply { addView(list) })
        list.addView(row(TITLE, 0xFFC7C7CC.toInt()))
        val runtime = WatchRuntime.get(this)
        val maps = runtime?.mirror?.maps().orEmpty()
        val all = Placements.all(maps)
        if (runtime == null || all.isEmpty() || id == Int.MIN_VALUE) {
            list.addView(row(TileSurface.NO_WIDGETS, 0xFFC7C7CC.toInt()))
            setResult(RESULT_CANCELED)
            return
        }
        for (p in all) {
            list.addView(row(Placements.title(p, maps), 0xFFF2F2F7.toInt()).apply {
                contentDescription = p.key()
                setOnClickListener {
                    runtime.mirror.select(surface, id, p)
                    Log.i(PhoneMirror.TAG, "$surface $id selected ${p.key()}")
                    WatchRuntime.requestAll(this@PlacementPickerActivity)
                    setResult(RESULT_OK)
                    finish()
                }
            })
        }
    }

    private fun row(s: String, color: Int): TextView = TextView(this).apply {
        text = s
        setTextSize(TypedValue.COMPLEX_UNIT_SP, 14f)
        setTextColor(color)
        gravity = Gravity.CENTER
        val pad = (10 * resources.displayMetrics.density).toInt()
        setPadding(pad, pad, pad, pad)
    }

    companion object {
        const val TITLE = "Choose a widget"
        /** The config action the complication data source declares. */
        const val ACTION_PICK = "git.s00d.widgets.wear.PICK_PLACEMENT"
    }
}
