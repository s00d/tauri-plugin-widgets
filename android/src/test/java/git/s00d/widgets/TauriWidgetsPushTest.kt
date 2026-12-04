package git.s00d.widgets

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import androidx.test.core.app.ApplicationProvider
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
import java.io.File

/** Server pushes forwarded from the app's FirebaseMessagingService. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class TauriWidgetsPushTest {
    private lateinit var c: Context
    private val nm get() = shadowOf(c.getSystemService(NotificationManager::class.java))

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
        shadowOf(c as android.app.Application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
    }

    private fun push(event: String, content: String, group: String? = null): Boolean =
        TauriWidgetsPush.handle(
            c,
            buildMap {
                put("tauriWidgets", "activity")
                put("event", event)
                put("content", content)
                group?.let { put("group", it) }
            },
        )

    private fun title(id: String): String? =
        nm.getNotification(ActivityNotifications.notificationId(c, id))
            ?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()

    private fun template(group: String, title: String) {
        c.getSharedPreferences(group, Context.MODE_PRIVATE).edit()
            .putString("activity-template:ride", """{"title":"$title {{data.n}}"}""").commit()
    }

    /** Given messages that are not ours, then handle declines them and posts nothing. */
    @Test
    fun foreignMessagesAreDeclined() {
        assertFalse(TauriWidgetsPush.handle(c, emptyMap()))
        assertFalse(TauriWidgetsPush.handle(c, mapOf("tauriWidgets" to "other", "event" to "start", "content" to """{"id":"a","title":"A"}""")))
        assertFalse(TauriWidgetsPush.handle(c, mapOf("event" to "start", "content" to """{"id":"a","title":"A"}""")))
        assertTrue(nm.allNotifications.isEmpty())
    }

    /**
     * Given a cold start, when pushes start, update and end an activity, then the group falls
     * back to the widget group, then to the persisted one; stale and late updates drop.
     */
    @Test
    fun startUpdateEndScenario() {
        // Fresh install, no group in the message: the widget group (package name here).
        assertNull(ActivityNotifications.lastGroup(c))
        template(c.packageName, "Pkg")
        assertTrue(push("start", """{"id":"r0","template":"ride","data":{"n":1}}"""))
        assertEquals("Pkg 1", title("r0"))
        assertEquals(c.packageName, ActivityNotifications.lastGroup(c))

        // A message group wins and is persisted for the next cold start.
        template("group.push", "Grp")
        assertTrue(push("start", """{"id":"r1","template":"ride","data":{"n":2},"timestamp":2000}""", "group.push"))
        assertEquals("Grp 2", title("r1"))
        assertEquals("group.push", ActivityNotifications.lastGroup(c))
        assertTrue(push("start", """{"id":"r2","template":"ride","data":{"n":3}}"""))
        assertEquals("Grp 3", title("r2"))

        // Same timestamp ordering as local updates.
        assertTrue(push("update", """{"id":"r1","title":"Old","timestamp":1000}"""))
        assertEquals("Grp 2", title("r1"))
        assertTrue(push("update", """{"id":"r1","title":"New","timestamp":3000}"""))
        assertEquals("New", title("r1"))

        // End; a late update does not bring it back; an update of an unknown id posts nothing.
        assertTrue(push("end", """{"id":"r1"}"""))
        assertFalse(ActivityNotifications.isActive(c, "r1"))
        assertNull(title("r1"))
        assertTrue(push("update", """{"id":"r1","title":"Late","timestamp":4000}"""))
        assertFalse(ActivityNotifications.isActive(c, "r1"))
        assertTrue(push("update", """{"id":"nope","title":"X"}"""))
        assertFalse(ActivityNotifications.isActive(c, "nope"))

        // Ours but unusable: consumed, nothing changes.
        val before = nm.allNotifications.size
        assertTrue(push("start", "not json"))
        assertTrue(push("start", """{"title":"no id"}"""))
        assertTrue(push("pause", """{"id":"r2","title":"X"}"""))
        assertEquals(before, nm.allNotifications.size)
        assertEquals("Grp 3", title("r2"))
    }

    /** Given the shared push fixture, when FCM's data arrives, then the activity shows it. */
    @Test
    fun sharedFixtureStarts() {
        val root = File(System.getProperty("fixtures.root")!!).parentFile!!
        val fcm = JSONObject(File(root, "activity-push/fcm-start.json").readText()).getJSONObject("message").getJSONObject("data")
        val data = fcm.keys().asSequence().associateWith { fcm.getString(it) }
        assertTrue(TauriWidgetsPush.handle(c, data))
        assertEquals("Order #42", title("order.42"))
        assertEquals("group.com.example.app", ActivityNotifications.lastGroup(c))
    }
}
