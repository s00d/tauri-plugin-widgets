package git.s00d.widgets.wear

import android.Manifest
import android.app.Activity
import android.content.Intent
import android.content.pm.PackageManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.util.TypedValue
import android.view.Gravity
import android.view.View
import android.widget.FrameLayout
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import androidx.wear.protolayout.LayoutElementBuilders
import androidx.wear.protolayout.StateBuilders
import androidx.wear.tiles.renderer.TileRenderer

/**
 * The watch app (ADR 0014 §5.4): every placement of every mirrored group, each drawn by the
 * tile mapper ([TileSurface.frame], all `list` rows) through `TileRenderer`, scrolling. Taps
 * go to the mirror; store changes redraw; static timers redraw each second while resumed.
 * Opened with extra `placement` it scrolls to it; with extra `url` (a tile link) it opens the
 * url on the phone ([WatchLinks]) and shows the result.
 */
open class TauriWatchActivity : Activity() {
    private val main = Handler(Looper.getMainLooper())
    private lateinit var scroll: ScrollView
    private lateinit var list: LinearLayout
    private lateinit var status: TextView
    private var focus: String? = null
    private val redraw: () -> Unit = { main.post { render() } }
    private val next = Runnable { render() }
    private var resumed = false

    /** Row views by placement key (tests read them). */
    val rows = LinkedHashMap<String, FrameLayout>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        window.setBackgroundDrawable(android.graphics.drawable.ColorDrawable(android.graphics.Color.BLACK))
        list = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER_HORIZONTAL
            setPadding(0, dp(24), 0, dp(24))
        }
        status = text("", 12f).apply { visibility = View.GONE }
        scroll = ScrollView(this).apply { addView(list) }
        setContentView(scroll)
        if (Build.VERSION.SDK_INT >= 33 && checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) {
            requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 1)
        }
        handle(intent)
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        handle(intent)
        if (resumed) render()
    }

    override fun onResume() {
        super.onResume()
        resumed = true
        WatchRuntime.watch(redraw)
        render()
    }

    override fun onPause() {
        resumed = false
        WatchRuntime.unwatch(redraw)
        main.removeCallbacks(next)
        super.onPause()
    }

    private fun handle(intent: Intent?) {
        intent ?: return
        intent.getStringExtra(WatchApp.EXTRA_PLACEMENT)?.let { focus = it }
        val url = intent.getStringExtra(ProtoLayoutRender.LINK_EXTRA) ?: return
        intent.removeExtra(ProtoLayoutRender.LINK_EXTRA)
        focus = null // the link's status is at the top: no placement scrolls it away
        show(OPENING)
        WatchLinks.open(this, url, mainExecutor) { ok -> show(if (ok) OPENED else "$OPEN_ON_PHONE\n$url") }
    }

    private fun show(s: String) {
        status.text = s
        status.visibility = View.VISIBLE
        scroll.post { scroll.scrollTo(0, 0) }
    }

    private fun dp(v: Int): Int = (v * resources.displayMetrics.density).toInt()

    private fun text(s: String, sp: Float): TextView = TextView(this).apply {
        text = s
        setTextSize(TypedValue.COMPLEX_UNIT_SP, sp)
        setTextColor(0xFFF2F2F7.toInt())
        gravity = Gravity.CENTER
    }

    /** Redraws every row from the replica; schedules the next redraw (timer, entries, freshness). */
    private fun render() {
        main.removeCallbacks(next)
        list.removeAllViews()
        rows.clear()
        list.addView(status)
        val runtime = WatchRuntime.get(this)
        if (runtime == null) {
            list.addView(text(TauriTileService.NO_DATA_LAYER, 13f))
            return
        }
        val maps = runtime.mirror.maps()
        val all = Placements.all(maps)
        if (all.isEmpty()) {
            list.addView(text(TileSurface.NO_WIDGETS, 13f))
            return
        }
        val m = resources.displayMetrics
        val wDp = m.widthPixels / m.density
        var wake = Long.MAX_VALUE
        var focused: View? = null
        for (p in all) {
            val frame = runtime.tile.frame(p, maps, wDp, wDp, null)
            val title = text(Placements.title(p, maps), 12f)
            list.addView(title)
            val box = FrameLayout(this)
            if (frame.overflow) {
                // Wider than the screen at the smallest font: the row scrolls sideways.
                // Inset to the inscribed square at both ends: any part scrolls into full view.
                val inset = ((m.widthPixels * (1 - TileSurface.ROUND_SAFE)) / 2).toInt()
                box.setPadding(inset, 0, inset, 0)
                val side = android.widget.HorizontalScrollView(this).apply { addView(box) }
                list.addView(side, LinearLayout.LayoutParams(m.widthPixels, LinearLayout.LayoutParams.WRAP_CONTENT))
            } else {
                list.addView(box, LinearLayout.LayoutParams(m.widthPixels, LinearLayout.LayoutParams.WRAP_CONTENT))
            }
            rows[p.key()] = box
            TileRenderer(this, mainExecutor, ::clicked).inflateAsync(
                LayoutElementBuilders.Layout.fromLayoutElement(frame.root),
                TileSurface.resourcesOf(frame.version, frame.images), box,
            )
            if (frame.ticking) wake = minOf(wake, TICK_MS)
            if (frame.freshnessMs > 0) wake = minOf(wake, frame.freshnessMs)
            if (p.key() == focus) focused = title
        }
        focused?.let { v -> scroll.post { scroll.scrollTo(0, v.top) } }
        if (wake != Long.MAX_VALUE && resumed) main.postDelayed(next, wake)
    }

    /** A LoadAction of a row (a tap of a button, toggle or list row). */
    private fun clicked(state: StateBuilders.State) {
        val (p, tap) = WearTap.decode(state.lastClickableId) ?: return
        WatchRuntime.get(this)?.mirror?.tap(p, tap)
    }

    companion object {
        const val TICK_MS = 1_000L
        const val OPENING = "Opening on your phone…"
        const val OPENED = "Opened on your phone"
        const val OPEN_ON_PHONE = "Open on your phone"
    }
}
