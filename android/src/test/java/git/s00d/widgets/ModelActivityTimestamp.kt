package git.s00d.widgets

import android.Manifest
import android.app.Notification
import android.app.NotificationManager
import android.content.Context
import androidx.test.core.app.ApplicationProvider
import io.kotest.property.Arb
import io.kotest.property.PropTestConfig
import io.kotest.property.arbitrary.bind
import io.kotest.property.arbitrary.choice
import io.kotest.property.arbitrary.constant
import io.kotest.property.arbitrary.element
import io.kotest.property.arbitrary.list
import io.kotest.property.arbitrary.map
import io.kotest.property.checkAll
import kotlinx.coroutines.runBlocking
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertThrows
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

/** Model: the activity out-of-order guard (post / end with optional timestamps) against a per-id map. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class ModelActivityTimestamp {
    private lateinit var c: Context
    private val g = "group.test"

    @Before
    fun setUp() {
        c = ApplicationProvider.getApplicationContext()
        shadowOf(c as android.app.Application).grantPermissions(Manifest.permission.POST_NOTIFICATIONS)
    }

    private fun title(id: String): String? =
        shadowOf(c.getSystemService(NotificationManager::class.java)).getNotification(ActivityNotifications.NOTIFY_TAG, ActivityNotifications.notificationId(c, id))
            ?.extras?.getCharSequence(Notification.EXTRA_TITLE)?.toString()

    private sealed interface Cmd
    private data class Post(val id: String, val ts: Long?) : Cmd
    private data class End(val id: String) : Cmd
    /** Invalid: a request without an id is rejected (IllegalArgumentException) and changes nothing. */
    private object PostNoId : Cmd { override fun toString() = "PostNoId" }

    /** Given generated post / end / id-less post sequences (negative timestamps included), when run on notifications and a model, then accepted / dropped / rejected outcomes and the shown title agree after every step. */
    @OptIn(io.kotest.common.ExperimentalKotest::class)
    @Test
    fun timestampGuardAgreesWithModel(): Unit = runBlocking {
        val ids = listOf("a", "b")
        val cmd: Arb<Cmd> = Arb.choice(
            Arb.bind(Arb.element(ids), Arb.element(listOf<Long?>(null, -1, 0, 1, 2, 3, 5, 8))) { id, ts -> Post(id, ts) },
            Arb.element(ids).map { End(it) },
            Arb.constant(PostNoId),
        )
        var run = 0
        checkAll(PropTestConfig(seed = 20261113L, iterations = 60), Arb.list(cmd, 1..20)) { cmds ->
            val prefix = "m${run++}."
            val active = mutableMapOf<String, Boolean>()
            val last = mutableMapOf<String, Long?>()
            val shownTitle = mutableMapOf<String, String>()
            for ((step, x) in cmds.withIndex()) {
                when (x) {
                    is Post -> {
                        val id = prefix + x.id
                        // A negative timestamp is no timestamp.
                        val ts = x.ts?.takeIf { it >= 0 }
                        val was = active[id] == true
                        val prev = last[id]
                        val want = !was || ts == null || prev == null || ts >= prev
                        val req = JSONObject().put("id", id).put("title", "s$step")
                        x.ts?.let { req.put("timestamp", it) }
                        assertEquals("$step $x in $cmds", want, ActivityNotifications.post(c, req, g))
                        if (want) {
                            active[id] = true
                            shownTitle[id] = "s$step"
                            if (ts != null) last[id] = ts else if (!was) last[id] = null
                        }
                    }
                    is End -> {
                        val id = prefix + x.id
                        assertEquals("$step $x in $cmds", active[id] == true, ActivityNotifications.end(c, id))
                        active[id] = false
                        last[id] = null
                    }
                    PostNoId -> assertThrows("$step in $cmds", IllegalArgumentException::class.java) {
                        ActivityNotifications.post(c, JSONObject().put("title", "s$step").put("timestamp", 9), g)
                    }
                }
                // Past the update window: a coalesced update shows (the window: StoryActivityNotifications).
                org.robolectric.Shadows.shadowOf(android.os.Looper.getMainLooper())
                    .idleFor(java.time.Duration.ofMillis(ActivityNotifications.MIN_UPDATE_INTERVAL_MS))
                for (id in ids.map { prefix + it }) {
                    val on = active[id] == true
                    assertEquals("$step active $id in $cmds", on, ActivityNotifications.isActive(c, id))
                    assertEquals("$step shown $id in $cmds", if (on) shownTitle[id] else null, title(id))
                }
            }
        }
        Unit
    }
}
