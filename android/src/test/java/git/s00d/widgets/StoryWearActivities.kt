package git.s00d.widgets

import android.content.Context
import git.s00d.widgets.wear.ActivityMirror
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Live activities on the watch (ADR 0014 §5.6): the phone's running ones travel as `activities`. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryWearActivities {
    private val a = "group.e2e.a"

    /** Given the phone's activity prefs, when snapshotted, then each recorded activity appears with its group, ts and shown content as an envelope (ADR 0015); none recorded: null. */
    @Test
    fun snapshotFromPrefs() {
        val rig = WearRig("w1")
        val p = rig.ctx.getSharedPreferences("${rig.tag}-acts", Context.MODE_PRIVATE)
        assertNull(ActivityMirror.snapshot(p))
        p.edit().putString("active:d", a).putString("content:d", """{"id":"d","title":"On its way"}""").putLong("ts:d", 5L)
            .putString("__group__", a).commit()
        val s = ActivityMirror.snapshot(p)!!
        val state = s.getJSONObject("d").getString("state")
        assertTrue(state, state.startsWith("{\"n\":"))
        s.getJSONObject("d").put("state", JSONObject(WidgetCodec.text(state)))
        assertEquals(canon(JSONObject("""{"d":{"group":"$a","ts":5,"state":{"id":"d","title":"On its way"}}}""")), canon(s))
        // The watch reads it back as the content.
        val back = ActivityMirror.read(JSONObject().put("activities", ActivityMirror.snapshot(p)))
        assertEquals("On its way", back["d"]?.getJSONObject("content")?.getString("title"))
    }

    /** Given an activity the phone posted, then a reboot (the notification gone, its record still stored), when snapshotted with the phone's running test (as the phone runtime does), then it is mirrored before the reboot and not after. */
    @Test
    fun staleRecordIsNotMirrored() {
        val c = org.robolectric.RuntimeEnvironment.getApplication()
        org.robolectric.Shadows.shadowOf(c).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
        assertTrue(ActivityNotifications.post(c, JSONObject("""{"id":"r","title":"Ride"}"""), a))
        val p = c.getSharedPreferences(ActivityMirror.PREFS, Context.MODE_PRIVATE)
        val running = { id: String -> ActivityNotifications.isActive(c, id) }
        assertTrue(ActivityMirror.snapshot(p, running)!!.has("r"))
        c.getSystemService(android.app.NotificationManager::class.java).cancelAll()
        ActivityNotifications.processRestarted()
        assertTrue("the stored record alone still lists it", ActivityMirror.snapshot(p)!!.has("r"))
        assertNull(ActivityMirror.snapshot(p, running))
    }

    /** Given an activity started, updated and ended on the phone, when mirrored, then the watch's surface gets each snapshot; its action button queues `activity.<id>` once. */
    @Test
    fun startUpdateEnd() {
        val rig = WearRig("w1")
        rig.write(a, "config:w" to "{}")
        rig.settle()
        fun act(title: String) = JSONObject().put("d", JSONObject().put("group", a).put("ts", 1)
            .put("state", WidgetCodec.envelope(JSONObject().put("title", title).toString())))
        rig.activities = act("Packed"); rig.phone.mirror(); rig.settle()
        rig.activities = act("On its way"); rig.phone.mirror(); rig.settle()
        rig.activities = null; rig.phone.mirror(); rig.settle()
        val seen = rig.surfaces.getValue("w1").activitySnapshots
        assertEquals(listOf("Packed", "On its way", null), seen.map { it["d"]?.getJSONObject("content")?.getString("title") })
        rig.phone.mirror(); rig.watch().start(); rig.settle()
        assertEquals("no repeat for an unchanged snapshot", 3, seen.size)
        rig.watch().activityTap(a, "d", "cancel")
        rig.settle()
        assertTrue(rig.pending(a).single().let { it.getString("widgetId") == "activity.d" && it.getString("action") == "cancel" })
    }
}
