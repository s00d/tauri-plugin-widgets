package git.s00d.widgets

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import androidx.test.core.app.ApplicationProvider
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

/** Server pushes forwarded from the app's FirebaseMessagingService. Shared payloads: [CorpusActivityPush]. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [24, 26, 31, 34, 35])
class StoryActivityPush {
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
        nm.getNotification(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, id))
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
        // Fresh install, no group in the message: Rust's default `group.<identifier>`, not the package name.
        assertNull(ActivityNotifications.lastGroup(c))
        template(c.packageName, "Pkg")
        template("group.${c.packageName}", "Default")
        assertTrue(push("start", """{"id":"r0","template":"ride","data":{"n":1}}"""))
        assertEquals("Default 1", title("r0"))
        assertEquals("group.${c.packageName}", ActivityNotifications.lastGroup(c))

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

        // After a reboot / force-stop the notification is gone but the record is still stored:
        // a push update does not bring it back.
        assertTrue(push("start", """{"id":"boot","title":"Up"}"""))
        c.getSystemService(NotificationManager::class.java).cancelAll()
        ActivityNotifications.processRestarted()
        assertTrue(push("update", """{"id":"boot","title":"Revived"}"""))
        assertNull(title("boot"))
        assertFalse(ActivityNotifications.isActive(c, "boot"))
    }

    /**
     * Given activity A started in group g1 and then B in g2 (the last group), when a push
     * updates A from its template without a group, then A's own group g1 expands it, not g2.
     */
    @Test
    fun updateWithoutGroupUsesTheActivitysGroup() {
        template("group.g1", "One")
        template("group.g2", "Two")
        assertTrue(push("start", """{"id":"a","template":"ride","data":{"n":1}}""", "group.g1"))
        assertTrue(push("start", """{"id":"b","template":"ride","data":{"n":1}}""", "group.g2"))
        assertEquals("group.g2", ActivityNotifications.lastGroup(c))
        assertTrue(push("update", """{"id":"a","template":"ride","data":{"n":2}}"""))
        assertEquals("One 2", title("a"))
    }
}
