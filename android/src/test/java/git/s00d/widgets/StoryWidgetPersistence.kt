package git.s00d.widgets

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.os.Bundle
import androidx.test.core.app.ApplicationProvider
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowAlarmManager

/** Storage keys, placement binding, group resolution, the action queue, alarms and source backoff. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryWidgetPersistence {
    private lateinit var ctx: Context
    private val pkg get() = ctx.packageName

    @Before
    fun setUp() {
        ctx = ApplicationProvider.getApplicationContext()
    }

    private fun prefs(group: String) = ctx.getSharedPreferences(group, Context.MODE_PRIVATE)

    /** Given a placement of a fresh install, when the app ships `assets/tauri-widgets/initial.json` and later stores a config, then the read order is store → bundled default → none (the built-in placeholder). */
    @Test
    fun readOrderStoreThenBundleThenPlaceholder() {
        WidgetStoreKeys.bindInstance(ctx, 71, "w", "g.ro")
        val bundle = """{"widgets":{"w":{"small":{"type":"text","content":"bundled"}},"x":{"small":{"type":"text","content":"x"}}}}""".toByteArray()

        // 1. No store, no bundled file (the test app has no such asset): the placeholder.
        assertNull(BundledDefaults.bytes(ctx))
        Placement.read(ctx, 71).let { assertNull(it.configRaw); assertFalse(it.fromBundle) }

        // 2. Bundled default of this widget id; ids it does not list and broken files give none.
        Placement.read(ctx, 71, bundle).let {
            assertTrue(it.fromBundle)
            assertEquals("bundled", JSONObject(it.configRaw!!).getJSONObject("small").getString("content"))
        }
        assertNull(BundledDefaults.rawConfig(bundle, "missing"))
        assertNull(BundledDefaults.rawConfig("not json".toByteArray(), "w"))
        assertNull(BundledDefaults.rawConfig("""{"w":{}}""".toByteArray(), "w"))

        // 3. The app stores a config: it wins over the bundle.
        prefs("g.ro").edit().putString("config:w", """{"small":{"type":"text","content":"stored"}}""").commit()
        Placement.read(ctx, 71, bundle).let {
            assertFalse(it.fromBundle)
            assertEquals("stored", JSONObject(it.configRaw!!).getJSONObject("small").getString("content"))
        }
    }

    /** Given storage keys, groups and placements, when placements are bound and removed, then each reads the expected widget id and group. */
    @Test
    fun placementBindingAndGroupResolution() {
        // Storage keys shared with the Rust store.
        assertEquals("config:home", WidgetStoreKeys.configKey("home"))
        assertTrue(WidgetStoreKeys.isConfigKey("config:home"))
        assertFalse(WidgetStoreKeys.isConfigKey("pending_actions"))
        assertEquals("widgetId:7", WidgetStoreKeys.instanceWidgetIdKey(7))
        assertEquals("group:7", WidgetStoreKeys.instanceGroupKey(7))
        assertEquals("w", WidgetStoreKeys.scopedId("w", null))
        assertEquals("w", WidgetStoreKeys.scopedId("w", ""))
        assertEquals("w#7", WidgetStoreKeys.scopedId("w", "7"))
        assertEquals(listOf("config:w#7", "config:w"), WidgetStoreKeys.lookupKeys("config:", "w", "7"))
        assertEquals(listOf("data:w"), WidgetStoreKeys.lookupKeys("data:", "w", null))
        assertEquals(listOf("data:w"), WidgetStoreKeys.lookupKeys("data:", "w", ""))
        assertEquals("w" to "7", WidgetStoreKeys.splitScoped("w#7"))
        assertEquals("w" to null, WidgetStoreKeys.splitScoped("w"))
        assertEquals("w" to null, WidgetStoreKeys.splitScoped("w#"))
        assertEquals("config:w#7", WidgetSanitizer.sanitizeKey("config:w#7"))
        assertEquals("a_b", WidgetSanitizer.sanitizeKey(" a/b "))
        assertEquals("_", WidgetSanitizer.sanitizeKey("  "))
        assertEquals("fallback", WidgetSanitizer.sanitizeGroup("   ", "fallback"))
        assertEquals("group.a_b", WidgetSanitizer.sanitizeGroup(" group.a/b ", "f"))
        assertEquals("x", WidgetSanitizer.sanitizeGroup("x", "f"))

        // Nothing bound or stored: "default" widget in Rust's default group `group.<identifier>`.
        assertEquals("default", WidgetStoreKeys.resolveWidgetId(ctx, 42))
        assertEquals("group.$pkg", WidgetStoreKeys.resolveGroup(ctx))
        // A legacy store named like the package (older releases' default) still reads.
        prefs(pkg).edit().putString("config:w", "{}").commit()
        assertEquals(pkg, WidgetStoreKeys.resolveGroup(ctx))
        prefs(pkg).edit().clear().commit()
        // The plugin's default (`plugins.widgets.appGroup`, stored on load) comes before Rust's.
        WidgetStoreKeys.metaPrefs(ctx).edit().putString(WidgetStoreKeys.KEY_DEFAULT_GROUP, "group.conf").commit()
        assertEquals("group.conf", WidgetStoreKeys.resolveGroup(ctx))
        WidgetStoreKeys.metaPrefs(ctx).edit().remove(WidgetStoreKeys.KEY_DEFAULT_GROUP).commit()
        // `tauri_widget_group` on `<application>` counts too.
        val app = shadowOf(ctx.packageManager).getInternalMutablePackageInfo(pkg).applicationInfo!!
        app.metaData = Bundle().apply { putString("tauri_widget_group", "group.app") }
        assertEquals("group.app", WidgetStoreKeys.resolveGroup(ctx))
        app.metaData = null
        // A candidate group with a config wins.
        prefs("group.$pkg").edit().putString("config:w", "{}").commit()
        assertEquals("group.$pkg", WidgetStoreKeys.resolveGroup(ctx))
        // The receiver's `tauri_widget_group` meta-data comes first among candidates (blank ignored).
        val receiver = ActivityInfo().apply {
            packageName = pkg
            name = "git.s00d.widgets.TauriGlanceWidgetReceiver"
            metaData = Bundle().apply { putString("tauri_widget_group", " ") }
        }
        shadowOf(ctx.packageManager).addOrUpdateReceiver(receiver)
        assertEquals("group.$pkg", WidgetStoreKeys.resolveGroup(ctx))
        receiver.metaData = Bundle().apply { putString("tauri_widget_group", "group.meta") }
        shadowOf(ctx.packageManager).addOrUpdateReceiver(receiver)
        assertEquals("group.$pkg", WidgetStoreKeys.resolveGroup(ctx))
        prefs("group.meta").edit().putString("config:w", "{}").commit()
        assertEquals("group.meta", WidgetStoreKeys.resolveGroup(ctx))
        shadowOf(ctx.packageManager).removeReceiver(ComponentName(pkg, receiver.name))
        // Nothing has a config: the first candidate (meta-data gone → the default group).
        prefs("group.meta").edit().clear().commit()
        prefs("group.$pkg").edit().clear().commit()
        assertEquals("group.$pkg", WidgetStoreKeys.resolveGroup(ctx))
        prefs("group.$pkg").edit().putString("config:w", "{}").commit()
        // The active group, only when it has a config.
        WidgetStoreKeys.metaPrefs(ctx).edit()
            .putString(WidgetStoreKeys.KEY_ACTIVE_GROUP, "group.act")
            .putString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, "active").commit()
        assertEquals("group.$pkg", WidgetStoreKeys.resolveGroup(ctx))
        prefs("group.act").edit().putString("config:w", "{}").commit()
        assertEquals("group.act", WidgetStoreKeys.resolveGroup(ctx))
        assertEquals("active", WidgetStoreKeys.resolveWidgetId(ctx, 42))
        assertEquals("active", WidgetStoreKeys.resolveWidgetId(ctx))

        // Placements: bound ones read their own widget id and group (only when it has a config).
        WidgetStoreKeys.bindInstance(ctx, 7, "weather", "group.a")
        assertEquals("weather", WidgetStoreKeys.mappedWidgetId(ctx, 7))
        assertEquals("group.a", WidgetStoreKeys.mappedGroup(ctx, 7))
        assertEquals("weather", WidgetStoreKeys.resolveWidgetId(ctx, 7))
        assertEquals("group.act", WidgetStoreKeys.resolveGroup(ctx, 7))
        prefs("group.a").edit().putString("config:weather", "{}").commit()
        assertEquals("group.a", WidgetStoreKeys.resolveGroup(ctx, 7))
        assertTrue(WidgetStoreKeys.hasAnyConfig(prefs("group.a")))
        prefs("only-data").edit().putString("data:w", "{}").putString("pending_actions", "[]").commit()
        assertFalse(WidgetStoreKeys.hasAnyConfig(prefs("only-data")))
        assertFalse(WidgetStoreKeys.hasAnyConfig(prefs("empty")))
        // Without a group: the widget id only.
        WidgetStoreKeys.bindInstance(ctx, 8, "clock", null)
        assertEquals("clock", WidgetStoreKeys.mappedWidgetId(ctx, 8))
        assertNull(WidgetStoreKeys.mappedGroup(ctx, 8))
        // Ignored: negative id, blank widget id.
        WidgetStoreKeys.bindInstance(ctx, -1, "x", "g")
        WidgetStoreKeys.bindInstance(ctx, 9, "  ", "g")
        assertNull(WidgetStoreKeys.mappedWidgetId(ctx, 9))
        assertNull(WidgetStoreKeys.mappedWidgetId(ctx, -1))
        assertNull(WidgetStoreKeys.mappedGroup(ctx, -1))
        // id 0 is a real appWidgetId.
        WidgetStoreKeys.bindInstance(ctx, 0, "zero", "group.z")
        assertEquals("zero", WidgetStoreKeys.mappedWidgetId(ctx, 0))
        assertEquals("group.z", WidgetStoreKeys.mappedGroup(ctx, 0))
        // Removed placements fall back to the active widget; others keep theirs.
        WidgetStoreKeys.clearInstance(ctx, 0)
        assertNull(WidgetStoreKeys.mappedWidgetId(ctx, 0))
        WidgetStoreKeys.clearInstance(ctx, 7)
        assertNull(WidgetStoreKeys.mappedWidgetId(ctx, 7))
        assertNull(WidgetStoreKeys.mappedGroup(ctx, 7))
        assertEquals("active", WidgetStoreKeys.resolveWidgetId(ctx, 7))
        WidgetStoreKeys.clearInstance(ctx, -1)
        assertEquals("clock", WidgetStoreKeys.mappedWidgetId(ctx, 8))
    }

    /** Given an action queue, when taps are enqueued (and the queue is corrupted), then entries append in order and a corrupt queue restarts. */
    @Test
    fun actionQueueAppendsAndRecovers() {
        val g = "group.q"
        WidgetStoreKeys.enqueueAction(ctx, g, "tap", null, "w")
        WidgetStoreKeys.enqueueAction(ctx, g, "tap2", "  ", "w")
        WidgetStoreKeys.enqueueAction(ctx, g, "tap3", "p", "w#7")
        val arr = JSONArray((WidgetStoreKeys.read(prefs(g), WidgetStoreKeys.PENDING_ACTIONS) ?: "[]"))
        assertEquals(3, arr.length())
        assertEquals(listOf("tap", "tap2", "tap3"), (0 until 3).map { arr.getJSONObject(it).getString("action") })
        assertFalse(arr.getJSONObject(0).has("payload"))
        assertFalse(arr.getJSONObject(1).has("payload"))
        assertEquals("p", arr.getJSONObject(2).getString("payload"))
        assertEquals("w#7", arr.getJSONObject(2).getString("widgetId"))
        assertEquals(g, arr.getJSONObject(2).getString("group"))
        assertTrue(arr.getJSONObject(2).getLong("ts") > 0)
        // A corrupt queue restarts instead of failing the tap.
        prefs(g).edit().putString(WidgetStoreKeys.PENDING_ACTIONS, "{broken").commit()
        WidgetStoreKeys.enqueueAction(ctx, g, "after", null, "w")
        assertEquals(1, JSONArray((WidgetStoreKeys.read(prefs(g), WidgetStoreKeys.PENDING_ACTIONS) ?: "[]")).length())
    }

    /** Given placements 1 and 2 with state (2 with a picked instance) and 1 with its own config / data, when a backup restore renumbers them (1,2 → 7,8, then overlapping 7,8 → 8,9), then each new id reads what the old one did and the old ids hold nothing. */
    @Test
    fun restoreMovesPlacementsToNewIds() {
        val g = "g.restore"
        val inc = org.json.JSONObject("""{"n":"${'$'}inc"}""")
        prefs(g).edit().putString("config:w", """{"state":{"n":0}}""").commit()
        WidgetStoreKeys.bindInstance(ctx, 1, "w", g)
        WidgetStoreKeys.bindInstance(ctx, 2, "w", g)
        WidgetStoreKeys.setPlacementInstance(ctx, 2, "home")
        prefs(g).edit().putString("config:w#1", """{"state":{"n":10}}""").putString("data:w#1", """{"t":1}""").commit()
        repeat(3) { WidgetStoreKeys.applySetLocked(prefs(g), "w", "1", null, inc) }
        WidgetStoreKeys.applySetLocked(prefs(g), "w", "home", null, inc)

        /** What a placement shows: binding, instance, own config / data, state. */
        fun seen(id: Int): List<Any?> {
            val p = Placement.read(ctx, id)
            return listOf(p.group, p.widgetId, p.ownConfig, p.configRaw, p.hostData?.toString(),
                WidgetStoreKeys.readState(prefs(p.group), p.widgetId, p.instance, null)?.toString(),
                if (p.instance == id.toString()) "own" else p.instance)
        }
        val before = listOf(seen(1), seen(2))
        assertEquals(listOf(g, "w", true, """{"state":{"n":10}}""", """{"t":1}""", """{"n":3}""", "own"), before[0])
        assertEquals("home", before[1][6])

        val receiver = TauriGlanceWidgetReceiver()
        receiver.onRestored(ctx, intArrayOf(1, 2), intArrayOf(7, 8))
        assertEquals(before, listOf(seen(7), seen(8)))
        for (old in listOf(1, 2)) {
            assertNull(WidgetStoreKeys.mappedWidgetId(ctx, old))
            assertNull(WidgetStoreKeys.metaPrefs(ctx).getString(WidgetStoreKeys.INSTANCE_CHOICE_PREFIX + old, null))
        }
        assertTrue(prefs(g).all.keys.none { it.endsWith("#1") || it.endsWith("#2") })

        // Old and new ranges overlap: nothing is overwritten mid-move.
        receiver.onRestored(ctx, intArrayOf(7, 8), intArrayOf(8, 9))
        assertEquals(before, listOf(seen(8), seen(9)))
        assertNull(WidgetStoreKeys.mappedWidgetId(ctx, 7))
    }

    private fun alarm(): ShadowAlarmManager.ScheduledAlarm? =
        shadowOf(ctx.getSystemService(Context.ALARM_SERVICE) as AlarmManager).peekNextScheduledAlarm()

    private fun nextAlarm(): Long? = alarm()?.triggerAtMs

    /** Given a pending inexact alarm, when earlier, later, stale and post-reboot wakes are scheduled, then the earliest pending wake wins. */
    @Test
    fun alarmSchedulingKeepsTheEarliestWake() {
        val now = System.currentTimeMillis()
        WidgetScheduler.schedule(ctx, now + 60_000)
        assertEquals(now + 60_000, nextAlarm())
        assertTrue("idle-allowed, no exact permission", alarm()!!.allowWhileIdle)
        assertEquals(AlarmManager.RTC, alarm()!!.type)
        // A later one does not replace an earlier pending one; an earlier one does.
        WidgetScheduler.schedule(ctx, now + 120_000)
        assertEquals(now + 60_000, nextAlarm())
        WidgetScheduler.schedule(ctx, now + 30_000)
        assertEquals(now + 30_000, nextAlarm())

        // An alarm whose time passed without firing is stale: a later one replaces it.
        WidgetScheduler.schedule(ctx, now - 1_000)
        WidgetScheduler.schedule(ctx, now + 200_000)
        assertEquals(now + 200_000, nextAlarm())

        // After the alarm fired (cleared), any time schedules again.
        WidgetScheduler.clear(ctx)
        WidgetScheduler.schedule(ctx, now + 300_000)
        assertEquals(now + 300_000, nextAlarm())

        // Reboot: alarm and PendingIntent gone, next_at still stored → re-armed.
        val am = ctx.getSystemService(Context.ALARM_SERVICE) as AlarmManager
        val pi = PendingIntent.getBroadcast(
            ctx, 0, Intent(ctx, WidgetTickReceiver::class.java),
            PendingIntent.FLAG_NO_CREATE or PendingIntent.FLAG_IMMUTABLE,
        )!!
        am.cancel(pi)
        pi.cancel()
        assertNull(nextAlarm())
        WidgetScheduler.schedule(ctx, now + 400_000)
        assertEquals(now + 400_000, nextAlarm())

        // From a stored config: the next entry; nothing upcoming or no config → no new alarm.
        WidgetScheduler.clear(ctx)
        val at = System.currentTimeMillis() + 3_600_000
        WidgetScheduler.scheduleFor(ctx, """{"entries":[{"at":$at}]}""", null, null)
        assertEquals(at, nextAlarm())
        WidgetScheduler.clear(ctx)
        WidgetScheduler.scheduleFor(ctx, null, null, null)
        WidgetScheduler.scheduleFor(ctx, "{}", null, null)
        assertEquals(at, nextAlarm())
    }

    /** Given a redraw at a time with nothing after it (a countdown's end), when the live process's timer runs it, then the alarm for that time is gone: the tick does not run twice. */
    @Test
    fun liveRedrawCancelsItsAlarm() {
        val runs = mutableListOf<Long>()
        val seam = WidgetScheduler.redraw
        WidgetScheduler.redraw = { runs += System.currentTimeMillis() }
        try {
            val at = System.currentTimeMillis() + 5_000
            WidgetScheduler.redrawAt(ctx, at)
            assertEquals(at, nextAlarm())
            shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofSeconds(6))
            assertEquals(1, runs.size)
            assertNull("the alarm would redraw again", nextAlarm())
        } finally {
            WidgetScheduler.redraw = seam
        }
    }

    /** Given a cached `source` response, when a fetch fails, then the cache is kept and the next attempt waits a full refresh interval. */
    @Test
    fun sourceFailureBacksOffLikeASuccess() {
        val id = "w#1"
        assertNull(SourceFetch.read(ctx, id).attempt)
        SourceFetch.write(ctx, id, """{"t":1}""", 1_000)
        SourceFetch.recordFailure(ctx, id, 5_000)
        val c = SourceFetch.read(ctx, id)
        // Last good response kept; the failure is the last attempt.
        assertEquals(1_000L, c.ts)
        assertEquals(5_000L, c.attempt)
        assertEquals(1, (c.data as org.json.JSONObject).getInt("t"))
        assertFalse(SourceFetch.isDue(c.attempt, 5_000 + 15 * 60_000L - 1, 15))
        assertTrue(SourceFetch.isDue(c.attempt, 5_000 + 15 * 60_000L, 15))
        assertTrue(SourceFetch.isDue(null, 0, 15))
        // A success clears the failure stamp.
        SourceFetch.write(ctx, id, "{}", 9_000)
        assertNull(SourceFetch.read(ctx, id).failedAt)
        // Not due: no network, cached data and the attempt time come back.
        val now = System.currentTimeMillis()
        SourceFetch.recordFailure(ctx, id, now)
        val cfg = """{"source":{"url":"https://example.invalid/x","refreshMinutes":15}}"""
        val (data, at) = WidgetSource.enqueueIfDue(ctx, cfg, "g", "w", "1")
        assertEquals(now, at)
        assertEquals(0, (data as org.json.JSONObject).length())
        // The scheduler wakes one refresh after the failed attempt, not in a minute.
        assertEquals(now + 15 * 60_000L, WidgetScheduler.nextWakeMs(org.json.JSONObject(cfg), at, now + 1, 15))
    }
}
