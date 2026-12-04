package git.s00d.widgets

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProviderInfo
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import androidx.work.testing.WorkManagerTestInitHelper
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Lifecycle wakes of the home-screen receiver (ADR 0008 §2) and the placement list Rust diffs. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [23, 26, 31, 34, 35])
class StoryWidgetLifecycle {
    private lateinit var c: Context
    private val provider get() = ComponentName(c, TauriGlanceWidgetReceiver::class.java)
    private val woken = mutableListOf<String>()
    private var alive = false
    private val production = LifecycleWake.target

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
        WorkManagerTestInitHelper.initializeTestWorkManager(c)
        LifecycleWake.target = { if (alive) { g: String -> woken.add(g); Unit } else null }
    }

    @After
    fun tearDown() {
        LifecycleWake.target = production
    }

    private fun broadcast(action: String, vararg ids: Int, options: Bundle? = null) {
        val i = Intent(action).setComponent(provider).putExtra(AppWidgetManager.EXTRA_APPWIDGET_IDS, ids)
        if (ids.size == 1) i.putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, ids[0])
        if (options != null) i.putExtra(AppWidgetManager.EXTRA_APPWIDGET_OPTIONS, options)
        c.sendBroadcast(i)
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun place(id: Int, widgetId: String, group: String) {
        val info = AppWidgetProviderInfo().apply { provider = this@StoryWidgetLifecycle.provider }
        shadowOf(AppWidgetManager.getInstance(c)).addBoundWidget(id, info)
        WidgetStoreKeys.bindInstance(c, id, widgetId, group)
        c.getSharedPreferences(group, Context.MODE_PRIVATE).edit().putString("config:$widgetId", "{}").commit()
    }

    /**
     * Given two placements in two groups and no running app,
     * When the launcher updates, resizes and deletes them and the config activity finishes,
     * Then nothing is sent while the plugin is not alive; once it is, each callback sends
     * `widget-lifecycle-pending` for the groups of its ids (a deleted placement's group read
     * before its binding goes); and the placement list names each `appWidgetId` as its
     * `placement`, with the Edit choice as `instance`.
     */
    @Test
    fun receiverWakesTheLivePluginWithTheGroupsOfItsIds() {
        place(5, "clock", "g.a")
        place(6, "notes", "g.b")

        broadcast(AppWidgetManager.ACTION_APPWIDGET_UPDATE, 5, 6)
        broadcast(AppWidgetManager.ACTION_APPWIDGET_OPTIONS_CHANGED, 5, options = Bundle())
        assertEquals(emptyList<String>(), woken)

        alive = true
        broadcast(AppWidgetManager.ACTION_APPWIDGET_UPDATE, 5, 6)
        assertEquals(listOf("g.a", "g.b"), woken)
        woken.clear()
        broadcast(AppWidgetManager.ACTION_APPWIDGET_OPTIONS_CHANGED, 5, options = Bundle())
        assertEquals(listOf("g.a"), woken)
        woken.clear()

        WidgetStoreKeys.setPlacementInstance(c, 5, "home")
        val list = activePlacements(c)
        val entries = (0 until list.length()).map { list.getJSONObject(it) }.associateBy { it.getString("placement") }
        assertEquals(setOf("5", "6"), entries.keys)
        assertEquals("clock", entries.getValue("5").getString("widgetId"))
        assertEquals("home", entries.getValue("5").getString("instance"))
        assertEquals("6", entries.getValue("6").getString("instance"))

        broadcast(AppWidgetManager.ACTION_APPWIDGET_DELETED, 6)
        assertEquals(listOf("g.b"), woken)
        woken.clear()

        Robolectric.buildActivity(
            WidgetConfigActivity::class.java,
            Intent(c, WidgetConfigActivity::class.java).putExtra(AppWidgetManager.EXTRA_APPWIDGET_ID, 5),
        ).create()
        assertEquals(listOf("g.a"), woken)
    }
}
