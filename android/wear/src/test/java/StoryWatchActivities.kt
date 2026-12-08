package git.s00d.widgets

import android.app.Notification
import android.app.NotificationManager
import android.content.Intent
import git.s00d.widgets.wear.ProtoLayoutRender
import git.s00d.widgets.wear.TauriWearActivityReceiver
import git.s00d.widgets.wear.WatchActivities
import git.s00d.widgets.wear.WatchRuntime
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** The phone's live activities as watch notifications (ADR 0014 §5.6) over the watch runtime and a fake phone. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [33, 34, 36])
class StoryWatchActivities {
    private val g = "group.e2e.a"
    private lateinit var rig: WearRig
    private val bridged = mutableListOf<Set<String>>()
    private val seams = Pair(WatchActivities.bridging, WatchRuntime.updater)

    @Before
    fun setUp() {
        WatchActivities.bridging = { _, tags -> bridged += tags }
        rig = WearRig("w")
        val r = WatchRuntime.start(rig.ctx, rig.net.link("w"), rig.execs.getValue("w"), rig.clock::now) { rig.logs += "w: $it" }
        rig.useWatch("w", r.mirror)
        WatchRuntime.updater = { _, _ -> }
    }

    @After
    fun tearDown() {
        WatchActivities.bridging = seams.first
        WatchRuntime.updater = seams.second
    }

    private val nm get() = rig.ctx.getSystemService(NotificationManager::class.java)

    private fun shown(): List<Notification> = shadowOf(nm).activeNotifications
        .filter { it.tag == WatchActivities.TAG }.map { it.notification }

    private fun activities(vararg acts: Pair<String, JSONObject>) {
        rig.activities = JSONObject().apply { acts.forEach { (id, c) -> put(id, JSONObject().put("group", g).put("ts", rig.clock.ms).put("state", WidgetCodec.envelope(c.toString()))) } }
            .takeIf { it.length() > 0 }
        rig.write(g, "config:w" to """{"version":1,"small":{"type":"text","content":"x${rig.clock.ms++}"}}""")
        rig.settle()
    }

    private val delivery = JSONObject().put("title", "On its way").put("body", "2 stops").put("progress", 0.5)
        .put("actions", JSONArray().put(JSONObject().put("id", "cancel").put("label", "Cancel"))
            .put(JSONObject().put("id", "track").put("label", "Track").put("url", "myapp://track/42")))

    /** Given the watch runtime starts, then the phone's activity notifications are excluded from bridging (each activity shows once). */
    @Test
    fun phoneActivitiesAreNotBridged() {
        assertEquals(listOf(setOf("tauri-activity")), bridged)
    }

    /** Given a phone activity, when it is mirrored, then one ongoing notification shows title, body, progress and both actions; API 36 promotes it with a ProgressStyle, older APIs carry a Wear OngoingActivity. */
    @Test
    fun activityShowsAsOngoingNotification() {
        activities("delivery-42" to delivery)
        val n = shown().single()
        assertEquals("On its way", n.extras.getCharSequence(Notification.EXTRA_TITLE).toString())
        assertEquals("2 stops", n.extras.getCharSequence(Notification.EXTRA_TEXT).toString())
        assertTrue(n.flags and Notification.FLAG_ONGOING_EVENT != 0)
        assertEquals(listOf("Cancel", "Track"), n.actions.map { it.title.toString() })
        if (android.os.Build.VERSION.SDK_INT >= 36) {
            assertEquals("android.app.Notification\$ProgressStyle", n.extras.getString(Notification.EXTRA_TEMPLATE))
        } else {
            assertEquals(500, n.extras.getInt(Notification.EXTRA_PROGRESS))
            assertTrue(n.extras.containsKey("android.wearable.ongoingactivities.EXTENSIONS")) // the Wear OngoingActivity extension
        }
    }

    /** Given a shown activity, when it updates and then ends on the phone, then the same notification updates and then is cancelled. */
    @Test
    fun endedActivityIsCancelled() {
        activities("delivery-42" to delivery)
        activities("delivery-42" to JSONObject(delivery.toString()).put("title", "Arriving"))
        assertEquals("Arriving", shown().single().extras.getCharSequence(Notification.EXTRA_TITLE).toString())
        activities()
        assertTrue(shown().isEmpty())
    }

    /** Given a shown activity, when its plain action is tapped, then `activity.<id>` with the action reaches the phone's queue once. */
    @Test
    fun actionReachesThePhone() {
        activities("delivery-42" to delivery)
        val pi = shown().single().actions[0].actionIntent
        val sent = shadowOf(pi).savedIntent
        assertEquals(TauriWearActivityReceiver::class.java.name, sent.component!!.className)
        TauriWearActivityReceiver().onReceive(rig.ctx, sent)
        rig.settle()
        val q = rig.pending(g)
        assertEquals(1, q.size)
        assertEquals("activity.delivery-42", q[0].getString("widgetId"))
        assertEquals("cancel", q[0].getString("action"))
    }

    /** Given an action with a url, then it opens the watch app with the url (which hands it to the phone). */
    @Test
    fun urlActionOpensTheLink() {
        activities("delivery-42" to delivery)
        val sent: Intent = shadowOf(shown().single().actions[1].actionIntent).savedIntent
        assertEquals("myapp://track/42", sent.getStringExtra(ProtoLayoutRender.LINK_EXTRA))
    }

    /** Given notifications are off for the watch app, when an activity arrives, then nothing is posted. */
    @Test
    fun notificationsOffPostsNothing() {
        shadowOf(nm).setNotificationsEnabled(false)
        activities("delivery-42" to delivery)
        assertTrue(shown().isEmpty())
    }
}
