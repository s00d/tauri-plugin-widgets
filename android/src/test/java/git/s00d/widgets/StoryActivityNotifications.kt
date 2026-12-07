package git.s00d.widgets

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import androidx.core.app.NotificationCompat
import androidx.test.core.app.ApplicationProvider
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Live activities as ongoing notifications: env, lifecycle with templates, content mapping. The guard's model: [ModelActivityTimestamp]. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [24, 26, 31, 34, 35])
class StoryActivityNotifications {
    private lateinit var c: Context
    private val g = "group.test"

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
        shadowOf(c as android.app.Application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
    }

    private fun shown(id: String): Notification? =
        shadowOf(c.getSystemService(NotificationManager::class.java)).getNotification(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, id))

    /** Past the update window ([ActivityNotifications.MIN_UPDATE_INTERVAL_MS]): a coalesced update shows. */
    private fun settle() = shadowOf(android.os.Looper.getMainLooper()).idleFor(java.time.Duration.ofMillis(ActivityNotifications.MIN_UPDATE_INTERVAL_MS))

    private fun postAndGet(content: JSONObject): Notification {
        ActivityNotifications.post(c, content, g)
        settle()
        return shown(content.getString("id"))!!
    }

    private fun iconRes(a: Notification.Action) = a.getIcon()?.resId ?: 0
    private fun title(n: Notification?) = n?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()

    /** Given a template that reads `env`, when the request is before, at and after `staleAt`, then `env.isStale` flips at `staleAt` and platform / family are fixed. */
    @Test
    fun templateReadsEnv() {
        val req = JSONObject("""{"id":"e","title":"T","staleAt":1000}""")
        assertEquals("""{"platform":"android","family":"medium","isStale":false}""", ActivityNotifications.env(req, 999).toString())
        assertTrue(ActivityNotifications.env(req, 1000).getBoolean("isStale"))
        assertFalse(ActivityNotifications.env(JSONObject("""{"id":"e"}"""), Long.MAX_VALUE).getBoolean("isStale"))
        c.getSharedPreferences(g, Context.MODE_PRIVATE).edit().putString(
            "activity-template:env",
            """{"title":"{{env.platform}}","body":"stale={{env.isStale}}","subText":"{{env.family}}"}""",
        ).commit()
        // `staleAt` long past: the device clock reads it as stale.
        val out = ActivityNotifications.expandTemplate(c, JSONObject("""{"id":"e","title":"","template":"env","staleAt":1}"""), g)
        assertEquals("android", out.getString("title"))
        assertEquals("medium", out.getString("subText"))
        assertEquals("stale=true", out.getString("body"))
    }

    /** Given a fresh install whose app bundles `activities.ride` (ADR 0008 §1), when a request names `ride` before and after the app stores its own, then the read order is store → bundled → none. */
    @Test
    fun templateReadOrderStoreThenBundle() {
        val req = JSONObject("""{"id":"b","title":"","template":"ride","data":{"id":7}}""")
        assertEquals("", ActivityNotifications.expandTemplate(c, req, g, null).getString("title"))
        val bundle = """{"widgets":{},"activities":{"ride":{"title":"Bundled {{data.id}}"}}}""".toByteArray()
        assertEquals("Bundled 7", ActivityNotifications.expandTemplate(c, req, g, bundle).getString("title"))
        c.getSharedPreferences(g, Context.MODE_PRIVATE).edit()
            .putString("activity-template:ride", """{"title":"Stored {{data.id}}"}""").commit()
        assertEquals("Stored 7", ActivityNotifications.expandTemplate(c, req, g, bundle).getString("title"))
    }

    /** Given a registered template, when an activity starts, updates out of order and ends, then stale updates drop and a fresh start applies again. */
    @Test
    fun activityLifecycleWithTemplateAndStaleGuard() {
        c.getSharedPreferences(g, Context.MODE_PRIVATE).edit().putString(
            "activity-template:ride",
            """{"title":"Driver {{data.name}}","body":"ETA {{data.eta}} min","subText":"keep"}""",
        ).commit()
        // Template expansion: fields on the request win, a blank title takes the template's.
        val start = JSONObject("""{"id":"r1","title":"Override","template":"ride","data":{"name":"Ann","eta":4},"timestamp":2000}""")
        val expanded = ActivityNotifications.expandTemplate(c, start, g)
        assertEquals("Override", expanded.getString("title"))
        assertEquals("ETA 4 min", expanded.getString("body"))
        assertEquals("keep", expanded.getString("subText"))
        assertFalse(expanded.has("template") || expanded.has("data"))
        val blank = ActivityNotifications.expandTemplate(c, JSONObject("""{"id":"r1","title":" ","template":"ride","data":{"name":"Bo"},"subText":null}"""), g)
        assertEquals("Driver Bo", blank.getString("title"))
        assertEquals("keep", blank.getString("subText"))
        val unknown = JSONObject("""{"id":"r2","title":"T","template":"nope"}""")
        assertEquals(unknown.toString(), ActivityNotifications.expandTemplate(c, unknown, g).toString())

        // Start.
        assertFalse(ActivityNotifications.isActive(c, "r1"))
        assertTrue(ActivityNotifications.post(c, start, g))
        assertTrue(ActivityNotifications.isActive(c, "r1"))
        assertEquals("ETA 4 min", shown("r1")!!.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        assertEquals(listOf("r1"), ActivityNotifications.list(c))
        // Update with an older timestamp: dropped, the notification stays.
        assertFalse(ActivityNotifications.post(c, JSONObject("""{"id":"r1","title":"old","timestamp":1000}"""), g))
        assertEquals("Override", title(shown("r1")))
        // Same timestamp applies; no timestamp applies and keeps the last one as the guard.
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"r1","title":"same","timestamp":2000}"""), g))
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"r1","title":"v3"}"""), g))
        assertFalse(ActivityNotifications.post(c, JSONObject("""{"id":"r1","title":"late","timestamp":1500}"""), g))
        settle()
        assertEquals("v3", title(shown("r1")))
        // End clears the guard: a start with an older timestamp applies.
        assertTrue(ActivityNotifications.end(c, "r1"))
        assertNull(shown("r1"))
        assertFalse(ActivityNotifications.end(c, "r1"))
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"r1","title":"again","timestamp":10}"""), g))
        assertEquals("again", title(shown("r1")))
    }

    /** Given a running activity, when the user swipes it away (delete intent) or it disappears without one, then an update is refused as not running, nothing is re-posted, and a new start works. */
    @Test
    fun dismissedActivityIsNotRepostedByUpdate() {
        val nm = c.getSystemService(NotificationManager::class.java)
        fun update(id: String) = runCatching { ActivityNotifications.post(c, JSONObject().put("id", id).put("title", "upd"), g, start = false) }

        // Swipe: the system removes the notification and sends its delete intent.
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"sw","title":"T"}"""), g))
        assertTrue(update("sw").getOrThrow())
        settle()
        val delete = shown("sw")!!.deleteIntent
        assertNotNull("delete intent set", delete)
        nm.cancel(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, "sw"))
        ActivityActionReceiver().onReceive(c, shadowOf(delete).savedIntent)
        assertFalse(ActivityNotifications.isActive(c, "sw"))
        assertEquals("activity \"sw\" is not running", update("sw").exceptionOrNull()?.message)
        assertNull("not re-posted", shown("sw"))
        // Nothing was queued for the app: a dismissal is not an action.
        assertEquals("[]", (WidgetStoreKeys.read(c.getSharedPreferences(g, Context.MODE_PRIVATE), WidgetStoreKeys.PENDING_ACTIONS) ?: "[]"))

        // Start, then an update at once: `notify` is async, the notification may not be listed
        // yet (simulated: the shadow list is empty). `active:` is the truth, so it applies.
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"fast","title":"T"}"""), g))
        nm.cancel(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, "fast"))
        assertTrue(update("fast").getOrThrow())
        settle()
        assertEquals("upd", title(shown("fast")))
        assertTrue(ActivityNotifications.isActive(c, "fast"))
        // Never started: refused as well.
        assertTrue(update("never").isFailure)

        // A new start after the dismissal posts again.
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"sw","title":"again"}"""), g))
        assertEquals("again", title(shown("sw")))
    }

    /** Given running activities, when the device reboots or the app is force-stopped (the system dropped the notification, the record is still stored) or the process is only killed (the notification stays), then a gone one is not running: an update is refused and posts nothing, it is not listed, its record is cleared; a still-shown one keeps running. */
    @Test
    fun activityGoneAfterRebootIsNotRevived() {
        val nm = c.getSystemService(NotificationManager::class.java)
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"kept","title":"K"}"""), g))
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"boot","title":"B","timestamp":50}"""), g))
        // A new process: "boot" no longer shown, "kept" still is.
        nm.cancel(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, "boot"))
        ActivityNotifications.processRestarted()
        assertTrue(ActivityNotifications.isActive(c, "kept"))
        assertFalse(ActivityNotifications.isActive(c, "boot"))
        val upd = runCatching { ActivityNotifications.post(c, JSONObject("""{"id":"boot","title":"again"}"""), g, start = false) }
        assertEquals("activity \"boot\" is not running", upd.exceptionOrNull()?.message)
        assertNull("not re-posted", shown("boot"))
        assertEquals(listOf("kept"), ActivityNotifications.list(c))
        assertFalse(ActivityNotifications.end(c, "boot"))
        // A new start posts again.
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"boot","title":"new","timestamp":1}"""), g))
        assertEquals("new", title(shown("boot")))
        assertTrue(ActivityNotifications.isActive(c, "boot"))
    }

    /** Given running activities, when each ends with final content and `dismissAfterMs`, with `dismissalPolicy` `default` or `immediate`, or with nothing, then the final content stays (dismissable, removed after the delay; `default` keeps it up to 4 h like ActivityKit, `dismissAfterMs` wins) or the notification goes at once; either way the activity is over: an update is refused. */
    @Test
    fun endShowsFinalContentThenDismisses() {
        fun start(id: String) = assertTrue(ActivityNotifications.post(c, JSONObject().put("id", id).put("title", "Live"), g))
        fun timeout(n: Notification) = if (android.os.Build.VERSION.SDK_INT >= 26) n.timeoutAfter else null
        fun expect(ms: Long) = if (android.os.Build.VERSION.SDK_INT >= 26) ms else null

        start("after")
        assertTrue(ActivityNotifications.end(c, "after", JSONObject("""{"id":"after","title":"Delivered"}"""), 5000L, null))
        val done = shown("after")!!
        assertEquals("Delivered", title(done))
        assertEquals("dismissable", 0, done.flags and Notification.FLAG_ONGOING_EVENT)
        assertEquals(expect(5000L), timeout(done))
        assertFalse(ActivityNotifications.isActive(c, "after"))
        assertTrue(runCatching { ActivityNotifications.post(c, JSONObject("""{"id":"after","title":"x"}"""), g, start = false) }.isFailure)
        assertEquals("Delivered", title(shown("after")))
        assertFalse(ActivityNotifications.end(c, "after"))

        // No final content: the last one stays; `dismissAfterMs` wins over `immediate`.
        start("both")
        assertTrue(ActivityNotifications.end(c, "both", null, 1000L, "immediate"))
        assertEquals("Live", title(shown("both")))
        assertEquals(expect(1000L), timeout(shown("both")!!))

        start("def")
        assertTrue(ActivityNotifications.end(c, "def", JSONObject("""{"id":"def","title":"Final"}"""), null, "default"))
        assertEquals("Final", title(shown("def")))
        assertEquals(expect(4 * 3600 * 1000L), timeout(shown("def")!!))

        // `immediate`, or nothing: removed at once.
        start("now")
        assertTrue(ActivityNotifications.end(c, "now", JSONObject("""{"id":"now","title":"Final"}"""), null, "immediate"))
        assertNull(shown("now"))
        start("plain")
        assertTrue(ActivityNotifications.end(c, "plain"))
        assertNull(shown("plain"))
        assertFalse(ActivityNotifications.isActive(c, "plain"))
    }

    /** Given a running activity, when the app updates it every 70 ms (faster than Android lets a package post, and each re-post re-inflates an expanded notification), then one notify per [ActivityNotifications.MIN_UPDATE_INTERVAL_MS] window shows the latest content at the window's end; an update after a quiet window shows at once; an end drops a pending update. */
    @Test
    fun fastUpdatesAreCoalescedToTheLatest() {
        val looper = shadowOf(android.os.Looper.getMainLooper())
        val window = java.time.Duration.ofMillis(ActivityNotifications.MIN_UPDATE_INTERVAL_MS)
        fun update(t: String) = assertTrue(ActivityNotifications.post(c, JSONObject().put("id", "fast").put("title", t), g, start = false))
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"fast","title":"0"}"""), g))
        assertEquals("0", title(shown("fast")))
        for (i in 1..5) {
            looper.idleFor(java.time.Duration.ofMillis(70))
            update("$i")
            assertEquals("held until the window ends", "0", title(shown("fast")))
        }
        looper.idleFor(window)
        assertEquals("the latest of the window", "5", title(shown("fast")))
        looper.idleFor(window)
        update("quiet")
        assertEquals("after a quiet window: at once", "quiet", title(shown("fast")))

        update("pending")
        assertTrue(ActivityNotifications.end(c, "fast", JSONObject("""{"id":"fast","title":"Final"}"""), 5000L, null))
        looper.idleFor(window)
        assertEquals("an end drops the pending update", "Final", title(shown("fast")))
    }

    /** Given an activity whose actions name icons, when it updates again, then the icon is not looked up by name again: each lookup is up to 12 resource-name queries, and a music player updating ~14 times a second spent ~15 ms of each notification build on them. */
    @Test
    fun actionIconsAreLookedUpOncePerProcess() {
        var lookups = 0
        val base = c.resources
        val counting = object : android.content.ContextWrapper(c) {
            @Suppress("DEPRECATION")
            val res = object : android.content.res.Resources(base.assets, base.displayMetrics, base.configuration) {
                override fun getIdentifier(name: String?, defType: String?, defPackage: String?): Int {
                    lookups++
                    return base.getIdentifier(name, defType, defPackage)
                }
            }
            override fun getResources() = res
        }
        val name = "lookup.once.${System.nanoTime()}" // no other test has primed it
        val first = ActivityNotifications.actionIcon(counting, name)
        assertTrue("the first use looks the name up", lookups > 0)
        lookups = 0
        assertEquals(first, ActivityNotifications.actionIcon(counting, name))
        assertEquals("a later update reuses the id", 0, lookups)
    }

    /** Given a running activity with action buttons, when it ends with final content that still lists actions (or with none, keeping the last shown one) and `dismissAfterMs`, then the final notification shows no buttons: the activity is over, so nothing can tap an action of it. */
    @Test
    fun finalNotificationHasNoActions() {
        val acts = """[{"id":"stop","label":"Stop"},{"id":"tip","label":"Tip"}]"""
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"ride","title":"Live","actions":$acts}"""), g))
        assertEquals(2, shown("ride")!!.actions?.size ?: 0)
        assertTrue(ActivityNotifications.end(c, "ride", JSONObject("""{"id":"ride","title":"Arrived","actions":$acts}"""), 5000L, null))
        assertEquals("Arrived", title(shown("ride")))
        assertEquals(0, shown("ride")!!.actions?.size ?: 0)

        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"last","title":"Live","actions":$acts}"""), g))
        assertTrue(ActivityNotifications.end(c, "last", null, 5000L, null))
        assertEquals("Live", title(shown("last")))
        assertEquals(0, shown("last")!!.actions?.size ?: 0)
    }

    /** Given activity requests with timers, visibility and actions, when posted, then the notification maps every field (incl. the redacted copy, Samsung, Live Update plan). */
    @Test
    fun notificationContentMapsFields() {
        val ride = postAndGet(
            JSONObject().put("id", "ride.1").put("title", "Ride").put("subText", "Driver").put("shortCriticalText", "5 min")
                .put("startedAt", 1_000_000L).put("visibility", "secret").put("category", "navigation").put(
                    "actions",
                    JSONArray()
                        .put(JSONObject().put("id", "stop").put("label", "Stop").put("systemName", "pause.fill"))
                        .put(JSONObject().put("id", "open").put("label", "Open").put("url", "myapp://ride/1")),
                ),
        )
        assertEquals("Driver", ride.extras.getCharSequence(Notification.EXTRA_SUB_TEXT)?.toString())
        assertEquals("5 min", ride.extras.getString(ActivityNotifications.EXTRA_SHORT_CRITICAL_TEXT))
        assertEquals(Notification.VISIBILITY_SECRET, ride.visibility)
        assertEquals(Notification.CATEGORY_NAVIGATION, ride.category)
        // startedAt without endsAt → stopwatch counting up.
        assertEquals(1_000_000L, ride.`when`)
        assertTrue(ride.extras.getBoolean(Notification.EXTRA_SHOW_CHRONOMETER))
        assertFalse(ride.extras.getBoolean(Notification.EXTRA_CHRONOMETER_COUNT_DOWN))
        assertEquals(2, ride.actions.size)
        assertEquals(android.R.drawable.ic_media_pause, iconRes(ride.actions[0]))
        assertTrue(shadowOf(ride.actions[0].actionIntent).isBroadcastIntent)
        val open = shadowOf(ride.actions[1].actionIntent)
        assertTrue(open.isActivityIntent)
        assertEquals("myapp://ride/1", open.savedIntent.dataString)
        // secret: no public version.
        assertNull(ride.publicVersion)

        // Defaults; endsAt wins over startedAt (countdown); unknown symbol → no icon.
        val order = postAndGet(
            JSONObject().put("id", "order.2").put("title", "Order").put("endsAt", 9_000_000L).put("startedAt", 1_000L)
                .put("actions", JSONArray().put(JSONObject().put("id", "x").put("label", "X").put("systemName", "nope.symbol"))),
        )
        assertEquals(Notification.VISIBILITY_PUBLIC, order.visibility)
        assertEquals(Notification.CATEGORY_PROGRESS, order.category)
        assertNull(order.extras.getCharSequence(Notification.EXTRA_SUB_TEXT))
        assertNull(order.extras.getString(ActivityNotifications.EXTRA_SHORT_CRITICAL_TEXT))
        assertEquals(9_000_000L, order.`when`)
        assertTrue(order.extras.getBoolean(Notification.EXTRA_CHRONOMETER_COUNT_DOWN))
        assertEquals(0, iconRes(order.actions[0]))
        assertNull(order.publicVersion)
        // `tint` is a wire color like every other: `#RRGGBBAA` (the notification keeps it opaque) and short hex.
        assertEquals(0xFFFF0000.toInt(), postAndGet(JSONObject().put("id", "tint.1").put("title", "T").put("tint", "#ff000080")).color)
        assertEquals(0xFFFF0000.toInt(), postAndGet(JSONObject().put("id", "tint.2").put("title", "T").put("tint", "#f00")).color)

        // private: a redacted lock-screen copy (app name, progress, timer; no text, no actions).
        val lock = postAndGet(
            JSONObject().put("id", "lock.1").put("title", "Secret ride").put("body", "To 5 Main St")
                .put("visibility", "private").put("progress", 0.5).put("endsAt", 9_000_000L)
                .put("actions", JSONArray().put(JSONObject().put("id", "x").put("label", "X"))),
        )
        val pub = lock.publicVersion!!
        assertEquals(c.applicationInfo.loadLabel(c.packageManager).toString(), title(pub))
        assertNull(pub.extras.getCharSequence(Notification.EXTRA_TEXT))
        assertEquals(500, pub.extras.getInt(Notification.EXTRA_PROGRESS))
        assertEquals(9_000_000L, pub.`when`)
        assertTrue(pub.actions.isNullOrEmpty())

        // Mappings.
        assertEquals(NotificationCompat.VISIBILITY_PRIVATE, ActivityNotifications.visibility("private"))
        assertEquals(NotificationCompat.VISIBILITY_PUBLIC, ActivityNotifications.visibility("bogus"))
        for (cat in listOf("progress", "navigation", "transport", "workout", "status", "alarm", "service", "event")) {
            assertEquals(cat, ActivityNotifications.category(cat))
        }
        assertEquals(NotificationCompat.CATEGORY_PROGRESS, ActivityNotifications.category("bogus"))

        // Samsung One UI extras: only on Samsung, mapped from the content, redacted / hidden by visibility.
        val k = ActivityNotifications.SAMSUNG
        assertFalse(postAndGet(JSONObject().put("id", "sam.1").put("title", "T")).extras.containsKey(k + "style"))
        org.robolectric.shadows.ShadowBuild.setManufacturer("samsung")
        try {
            val n = postAndGet(JSONObject().put("id", "sam.1").put("title", "T"))
            assertEquals(1, n.extras.getInt(k + "style"))
            assertTrue(n.extras.containsKey(k + "chipIcon"))
        } finally {
            org.robolectric.shadows.ShadowBuild.reset()
        }
        val b = ActivityNotifications.samsungExtras(c, 
            JSONObject().put("title", "Pizza").put("body", "Out for delivery").put("shortCriticalText", "5 min")
                .put("tint", "#ff0000").put("progress", 0.42)
                .put("actions", JSONArray().put(JSONObject().put("id", "x").put("label", "X"))),
            "App", null,
        )!!
        assertEquals(1, b.getInt(k + "style"))
        assertEquals("Pizza", b.getString(k + "primaryInfo"))
        assertEquals("Out for delivery", b.getString(k + "secondaryInfo"))
        assertEquals("5 min", b.getString(k + "chipExpandedText"))
        assertEquals(0xFFFF0000.toInt(), b.getInt(k + "chipBgColor"))
        assertEquals(42, b.getInt(k + "progress"))
        assertEquals(100, b.getInt(k + "progressMax"))
        assertEquals(1, b.getInt(k + "actionType"))
        assertFalse(b.containsKey(k + "nowbarPrimaryInfo"))
        val plain = ActivityNotifications.samsungExtras(c, JSONObject().put("title", "T"), "App", null)!!
        assertEquals("T", plain.getString(k + "chipExpandedText"))
        assertFalse(plain.containsKey(k + "progress"))
        assertFalse(plain.containsKey(k + "actionType"))
        assertFalse(plain.containsKey(k + "secondaryInfo"))
        val priv = ActivityNotifications.samsungExtras(c, JSONObject().put("title", "T").put("body", "B").put("visibility", "private"), "App", null)!!
        assertEquals("App", priv.getString(k + "nowbarPrimaryInfo"))
        assertEquals("", priv.getString(k + "nowbarSecondaryInfo"))
        assertNull(ActivityNotifications.samsungExtras(c, JSONObject().put("title", "T").put("visibility", "secret"), "App", null))

        // Live Update progress plan (API 36 ProgressStyle); on API 34 no promotion, app settings page.
        assertNull(ActivityNotifications.progressPlan(c, JSONObject("""{"id":"a"}""")))
        val one = ActivityNotifications.progressPlan(c, JSONObject("""{"progress":0.25,"tint":"#ff0000"}"""))!!
        assertEquals(250, one.progress)
        assertEquals(listOf(1000 to android.graphics.Color.RED), one.segments)
        val multi = ActivityNotifications.progressPlan(c, 
            JSONObject("""{"progress":0.5,"progressSegments":[{"length":30,"color":"#00ff00"},{"length":70},{"length":0}],"progressPoints":[{"at":0.3,"color":"#0000ff"}]}"""),
        )!!
        // Lengths are relative: the track is scaled to 1000 keeping their ratios.
        assertEquals(500, multi.progress)
        assertEquals(listOf(300 to android.graphics.Color.GREEN, 700 to null), multi.segments)
        assertEquals(listOf(300 to android.graphics.Color.BLUE), multi.points)
        // Fractional lengths keep their ratio (not truncated to 0); a point at 0 is moved to 1
        // (ProgressStyle.Point needs a position above 0).
        val frac = ActivityNotifications.progressPlan(c, 
            JSONObject("""{"progress":0.5,"progressSegments":[{"length":0.25,"color":"#00ff00"},{"length":0.75}],"progressPoints":[{"at":0}]}"""),
        )!!
        assertEquals(listOf(250 to android.graphics.Color.GREEN, 750 to null), frac.segments)
        assertEquals(500, frac.progress)
        assertEquals(listOf(1 to null), frac.points)
        assertFalse(ActivityNotifications.canPostPromoted(c))
        val settings = ActivityNotifications.promotionSettingsIntent(c)
        if (android.os.Build.VERSION.SDK_INT >= 26) {
            assertEquals(android.provider.Settings.ACTION_APP_NOTIFICATION_SETTINGS, settings.action)
            assertEquals(c.packageName, settings.getStringExtra(android.provider.Settings.EXTRA_APP_PACKAGE))
        } else {
            // No per-app notification screen before API 26: the app details page.
            assertEquals(android.provider.Settings.ACTION_APPLICATION_DETAILS_SETTINGS, settings.action)
            assertEquals("package:${c.packageName}", settings.dataString)
        }
    }
}
