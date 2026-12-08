package git.s00d.widgets

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File

/** Shared `tests/activity-push` payloads (the push crate, Swift and Rust read the same files) through [TauriWidgetsPush.handle]. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [24, 26, 31, 34, 35])
class CorpusActivityPush {
    private lateinit var c: Context

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
        shadowOf(c as android.app.Application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
    }

    private val dir get() = File(File(System.getProperty("fixtures.root")!!).parentFile!!, "activity-push")
    private fun read(name: String) = JSONObject(File(dir, name).readText())

    /** Given every shared push file, when FCM's `data` arrives, then the notification shows `content.json` and the group of `message.json`, and the APNs copy carries the same content. */
    @Test
    fun sharedFixtures() {
        // Every file in the corpus is consumed here: a new one must get a case.
        assertEquals(
            setOf(
                "apns-start.json", "content.json", "escaped-near-limit.json", "fcm-start.json", "message.json",
                "compressed-apns-start.json", "compressed-content.json", "compressed-fcm-start.json",
                "compressed-n-mismatch.json", "compressed-over-cap.json",
                // APNs widget / control reload headers: no Android side, checked by the push crate's
                // `corpus_fixtures::reloads_are_the_fixture`.
                "apns-reload.json",
                // `set` in a slot: refused by the plugin (`validate`) and the push crate before sending.
                "set-in-slot.json",
            ),
            dir.listFiles { f -> f.extension == "json" }!!.map { it.name }.toSet(),
        )
        val content = read("content.json")
        val message = read("message.json")
        val fcm = read("fcm-start.json").getJSONObject("message").getJSONObject("data")
        // The content state is always an envelope (ADR 0015).
        val pushed = JSONObject(WidgetCodec.text(fcm.getString("content")))
        val apns = JSONObject(WidgetCodec.text(read("apns-start.json").getJSONObject("aps").getJSONObject("content-state").getString("json")))

        // Both transports carry the content plus the message timestamp; FCM carries the message group.
        assertEquals(canon(pushed), canon(apns))
        assertEquals(message.getLong("timestamp"), pushed.getLong("timestamp"))
        pushed.remove("timestamp")
        assertEquals(canon(content), canon(pushed))
        assertEquals(message.getString("group"), fcm.getString("group"))
        assertEquals(message.getString("event"), fcm.getString("event"))

        val data = fcm.keys().asSequence().associateWith { fcm.getString(it) }
        assertTrue(TauriWidgetsPush.handle(c, data))
        val id = content.getString("id")
        val n = shadowOf(c.getSystemService(NotificationManager::class.java)).getNotification(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, id))!!
        assertTrue(ActivityNotifications.isActive(c, id))
        assertEquals(content.getString("title"), n.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString())
        assertEquals(content.getString("body"), n.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        assertEquals((content.getDouble("progress") * 1000).toInt(), n.extras.getInt(Notification.EXTRA_PROGRESS))
        assertEquals(content.getLong("endsAt"), n.`when`)
        val actions = content.getJSONArray("actions")
        assertEquals((0 until actions.length()).map { actions.getJSONObject(it).getString("label") }, n.actions.map { it.title.toString() })
        assertEquals(message.getString("group"), ActivityNotifications.lastGroup(c))
    }

    /**
     * Given `compressed-fcm-start.json` (the push crate's `{"n", "z"}` envelope of
     * `compressed-content.json`), when FCM's `data` arrives, then the notification shows that
     * content and the inflated state is the content plus the message timestamp; given the
     * zlib-made `compressed-n-mismatch.json` / `compressed-over-cap.json` as the state, then
     * the push is ours but dropped: no notification, nothing active.
     */
    @Test
    fun compactStatesInflateOrAreDropped() {
        val content = read("compressed-content.json")
        val message = read("message.json")
        val fcm = read("compressed-fcm-start.json").getJSONObject("message").getJSONObject("data")
        val state = fcm.getString("content")
        assertEquals(setOf("z", "n"), JSONObject(state).keys().asSequence().toSet())
        assertEquals(state, read("compressed-apns-start.json").getJSONObject("aps").getJSONObject("content-state").getString("json"))

        val inflated = ActivityNotifications.decodeState(state)!!
        assertEquals(message.getLong("timestamp"), inflated.getLong("timestamp"))
        inflated.remove("timestamp")
        assertEquals(canon(content), canon(inflated))

        val data = fcm.keys().asSequence().associateWith { fcm.getString(it) }
        assertTrue(TauriWidgetsPush.handle(c, data))
        val nm = shadowOf(c.getSystemService(NotificationManager::class.java))
        val n = nm.getNotification(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, "order.77"))!!
        assertEquals("Order #77", n.extras.getCharSequence(Notification.EXTRA_TITLE)?.toString())
        assertEquals(content.getString("body"), n.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString())
        assertEquals(620, n.extras.getInt(Notification.EXTRA_PROGRESS))

        for (name in listOf("compressed-n-mismatch.json", "compressed-over-cap.json")) {
            val bad = read(name).getString("json")
            assertNull(name, ActivityNotifications.decodeState(bad))
            val before = nm.allNotifications.size
            assertTrue(name, TauriWidgetsPush.handle(c, mapOf("tauriWidgets" to "activity", "event" to "start", "content" to bad)))
            assertEquals(name, before, nm.allNotifications.size)
        }
        assertEquals("a", ActivityNotifications.decodeState("""{"id":"a","title":"T"}""")!!.getString("id"))
    }

    /** Given `escaped-near-limit.json` (over ActivityKit's 4 KiB once escaped, an iOS-only limit), when Android posts it, then it shows the head of the body. */
    @Test
    fun escapedNearLimitPostsOnAndroid() {
        val content = read("escaped-near-limit.json")
        assertTrue(ActivityNotifications.post(c, content, "g"))
        val n = shadowOf(c.getSystemService(NotificationManager::class.java))
            .getNotification(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, content.getString("id")))!!
        // The framework cuts notification text (1024 chars on 34); the shown text is the body's head.
        val got = n.extras.getCharSequence(Notification.EXTRA_TEXT)?.toString()!!
        assertTrue(got.isNotEmpty() && content.getString("body").startsWith(got))
    }

    /** Given `tests/fixtures/plugin/default-group.json` (Rust `with_defaults` runs it too), when a push arrives on a cold start without a group, then the plugin's default group is Rust's `group.<identifier>` for every package. */
    @Test
    fun defaultGroupIsRustsDefault() {
        val cases = JSONObject(File(System.getProperty("fixtures.root")!!, "plugin/default-group.json").readText()).getJSONArray("cases")
        for (i in 0 until cases.length()) {
            val k = cases.getJSONObject(i)
            assertEquals(k.toString(), k.getString("group"), WidgetStoreKeys.defaultGroup(k.getString("androidPackage")))
        }
        assertTrue(cases.length() > 0)
    }
}
