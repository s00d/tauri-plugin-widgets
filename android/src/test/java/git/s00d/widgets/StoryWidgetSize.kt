package git.s00d.widgets

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProviderInfo
import android.content.ComponentName
import android.content.Context
import android.os.Build
import android.os.Bundle
import android.util.SizeF
import android.widget.FrameLayout
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.compose
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/**
 * The size branch a placed widget shows, from the options the launcher reports
 * (`OPTION_APPWIDGET_SIZES` on 31+, MIN/MAX width-height before), through Glance's own
 * Exact-mode sizing and [TauriGlanceWidget.provideGlance].
 *
 * Placements use `addBoundWidget`, not `createWidget`: the latter sends APPWIDGET_UPDATE to
 * the receiver, whose Glance session runs on its own coroutine and races the test.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [24, 26, 31, 34, 35])
class StoryWidgetSize {
    private lateinit var c: Context
    private var nextId = 40

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
        WorkManagerTestInitHelper.initializeTestWorkManager(c)
    }

    private fun text(s: String) = JSONObject().put("type", "text").put("content", s)

    /** A placement whose small / medium / large branches show S / M / L; returns its appWidgetId. */
    private fun place(receiver: Class<*> = TauriGlanceWidgetReceiver::class.java): Int {
        val id = nextId++
        shadowOf(AppWidgetManager.getInstance(c)).addBoundWidget(id, AppWidgetProviderInfo().apply {
            provider = ComponentName(c, receiver)
        })
        WidgetStoreKeys.bindInstance(c, id, "sized", "g.size")
        val cfg = JSONObject().put("version", 1).put("small", text("S")).put("medium", text("M")).put("large", text("L"))
        c.getSharedPreferences("g.size", Context.MODE_PRIVATE).edit().putString("config:sized", cfg.toString()).commit()
        return id
    }

    /** One size as the launcher reports it: min = max (portrait = landscape) and, on 31+, the size list. */
    private fun options(w: Int, h: Int, sizes: List<SizeF>? = null, category: Int? = null) = Bundle().apply {
        putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_WIDTH, w)
        putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_WIDTH, w)
        putInt(AppWidgetManager.OPTION_APPWIDGET_MIN_HEIGHT, h)
        putInt(AppWidgetManager.OPTION_APPWIDGET_MAX_HEIGHT, h)
        if (sizes != null && Build.VERSION.SDK_INT >= 31) {
            putParcelableArrayList(AppWidgetManager.OPTION_APPWIDGET_SIZES, ArrayList(sizes))
        }
        category?.let { putInt(AppWidgetManager.OPTION_APPWIDGET_HOST_CATEGORY, it) }
    }

    /** Texts the launcher shows for [id] once the widget composes with [opts]. */
    private suspend fun shown(id: Int, opts: Bundle): List<String> {
        AppWidgetManager.getInstance(c).updateAppWidgetOptions(id, opts)
        val rv = TauriGlanceWidget().compose(c, GlanceAppWidgetManager(c).getGlanceIdBy(id), opts)
        val out = mutableListOf<String>()
        fun walk(n: JSONObject) {
            n.optString("text").takeIf { it.isNotEmpty() }?.let { out += it }
            val k = n.optJSONArray("children") ?: return
            for (i in 0 until k.length()) walk(k.getJSONObject(i))
        }
        walk(RenderHarness.dumpTree(rv.apply(c, FrameLayout(c))))
        return out
    }

    /** Given placements resized by the launcher, when each composes, then the branch follows the reported dp size, a lock-screen host gets small and on 31+ the size list beats min/max. */
    @Test
    // runBlocking, not runTest: Glance's own session (layout DataStore, snapshot manager) runs
    // on its threads, so no TestScheduler can drive it, and runTest's timeout would put a
    // wall-clock limit on that work. runBlocking waits for it however loaded the machine is.
    fun launcherSizePicksTheBranch(): Unit = runBlocking {
        // Thresholds as familyFor: large from 320×260, medium from 180×110.
        assertEquals(listOf("S"), shown(place(), options(170, 170, listOf(SizeF(170f, 170f)))))
        assertEquals(listOf("M"), shown(place(), options(360, 170, listOf(SizeF(360f, 170f)))))
        assertEquals(listOf("L"), shown(place(), options(360, 380, listOf(SizeF(360f, 380f)))))
        // Lock screen / cover screen: small however large the cell.
        assertEquals(
            listOf("S"),
            shown(place(), options(360, 380, listOf(SizeF(360f, 380f)), AppWidgetProviderInfo.WIDGET_CATEGORY_KEYGUARD)),
        )
        // 31+: the launcher's size list wins over min/max; before, min/max is all there is.
        val listed = shown(place(), options(170, 170, listOf(SizeF(360f, 380f))))
        assertEquals(listOf(if (Build.VERSION.SDK_INT >= 31) "L" else "S"), listed)
    }

    /**
     * Given placements added from the three picker entries (2×2, 4×2, 4×4) and one from the
     * old generic entry, when the launcher has reported no size yet, then each entry draws
     * its own family (the generic one its size from the provider info, here none: small);
     * once a size is reported the size wins (resize), for the old entry as before; and every
     * placement counts as ours.
     */
    @Test
    fun pickerEntryGivesTheFirstFamilyAndTheSizeWinsAfter(): Unit = runBlocking {
        val small = place(TauriGlanceWidgetReceiverSmall::class.java)
        val medium = place(TauriGlanceWidgetReceiverMedium::class.java)
        val large = place(TauriGlanceWidgetReceiverLarge::class.java)
        val old = place()
        assertEquals(listOf("S"), shown(small, Bundle()))
        assertEquals(listOf("M"), shown(medium, Bundle()))
        assertEquals(listOf("L"), shown(large, Bundle()))
        assertEquals(listOf("S"), shown(old, Bundle()))
        // Resized: the large entry at 2×2 is small, the small entry at 4×4 large; the old entry follows its size.
        assertEquals(listOf("S"), shown(large, options(135, 214, listOf(SizeF(135f, 214f)))))
        assertEquals(listOf("L"), shown(small, options(285, 443, listOf(SizeF(285f, 443f)))))
        assertEquals(listOf("M"), shown(old, options(285, 214, listOf(SizeF(285f, 214f)))))
        assertEquals(listOf(small, medium, large, old), WidgetReceivers.ids(c).filter { it >= small }.sorted())
        assertEquals(listOf("small", "medium", "large", null), listOf(small, medium, large, old).map { WidgetReceivers.pickedFamily(c, it) })
    }
}
