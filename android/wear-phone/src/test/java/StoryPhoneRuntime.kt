package git.s00d.widgets

import android.content.Context
import android.os.Looper
import androidx.test.core.app.ApplicationProvider
import git.s00d.widgets.ActivityNotifications
import git.s00d.widgets.wear.BlobStore
import git.s00d.widgets.wear.PhoneRuntime
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.TauriWearPhoneService
import git.s00d.widgets.wear.WatchMirror
import git.s00d.widgets.wear.WearHooks
import git.s00d.widgets.wear.WearWire
import git.s00d.widgets.wear.WireJson
import org.json.JSONArray
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import java.io.File
import java.util.concurrent.Executor
import javax.crypto.KeyGenerator

/**
 * The Wear OS phone module as an app gets it (ADR 0014 §10.4): [PhoneRuntime] over the real
 * stores of the app process (group prefs, registry, source cache, secrets, activities), the
 * [TauriWearPhoneService] entry points, a [FakeWearNetwork] in place of the Data Layer and a
 * real [WatchMirror] on the other end.
 */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryPhoneRuntime {
    private val ctx: Context = ApplicationProvider.getApplicationContext()
    private val net = phoneAndWatches("w1")
    private val inline = Executor { it.run() }
    private val watchExec = ManualExecutor()
    private val logs = mutableListOf<String>()
    private val surfaces = FakeSurfaces()
    private val watchSecrets = FakeWatchSecrets()
    private lateinit var watch: WatchMirror
    private lateinit var service: TauriWearPhoneService
    private val keystore = Secrets.key
    private val a = "group.e2e.a"
    private val b = "group.e2e.b"

    @Before
    fun setUp() {
        val k = KeyGenerator.getInstance("AES").apply { init(256) }.generateKey()
        Secrets.key = { k }
        watch = WatchMirror(
            net.link("w1"), { g -> ctx.getSharedPreferences("w1__$g", Context.MODE_PRIVATE) },
            ctx.getSharedPreferences("w1__meta", Context.MODE_PRIVATE), BlobStore(File(ctx.filesDir, "w1-blobs"), 4L shl 20), File(ctx.filesDir, "w1-install"),
            watchSecrets, surfaces, watchExec, log = { logs += "w1: $it" },
        )
        net.onData["w1"] = { watch.receive(it) }
        net.onCapability["w1"] = { watch.start() }
        service = Robolectric.buildService(TauriWearPhoneService::class.java).create().get()
        net.onData["phone"] = { service.received(it) }
        net.onRequest["phone"] = { path, bytes -> service.onRequest("w1", path, bytes)!!.result }
    }

    @After
    fun tearDown() {
        PhoneRuntime.stop()
        Secrets.key = keystore
        WearHooks.pendingActions = null
    }

    private fun write(group: String, vararg kv: Pair<String, String>) {
        WidgetStoreKeys.updateLocked(WidgetStoreKeys.prefs(ctx, group)) { m -> kv.forEach { (k, v) -> m.putText(k, v) }; true }
    }

    /** Main looper (prefs listeners), then the network and the watch, until quiet. */
    private fun settle() {
        repeat(100) {
            shadowOf(Looper.getMainLooper()).idle()
            if (net.deliver() + watchExec.drain() == 0) return
        }
        error("did not settle")
    }

    private fun mirrored(): JSONObject =
        WireJson.obj(String(net.items("phone").single { it.path == WearWire.PATH_MIRROR }.bytes!!))!!

    private fun start() = PhoneRuntime.start(ctx, net.link("phone"), inline, log = { logs += "phone: $it" })

    private fun pending(group: String): JSONArray =
        JSONArray(WidgetStoreKeys.read(ctx.getSharedPreferences(group, Context.MODE_PRIVATE), WidgetStoreKeys.PENDING_ACTIONS) ?: "[]")

    /**
     * Given a group written before the runtime starts, when it starts, then the context carries
     * it and the status hook answers; when another group is opened and written later, a
     * running activity starts and a secret changes, then each reaches the context through the
     * prefs listeners alone (nobody calls `mirror()`); after `stop()` the hook is gone.
     */
    @Test
    fun listenersMirrorEveryStoreChange() {
        write(a, "config:w" to """{"version":1,"small":{"type":"text","content":"a"}}""")
        start()
        settle()
        assertEquals(listOf(a), mirrored().getJSONObject("groups").keys().asSequence().toList())
        val status = WearHooks.status!!.invoke()
        assertEquals(true, status.getBoolean("watchAppInstalled"))
        assertEquals(true, status.getBoolean("mirroring"))

        write(b, "config:w" to """{"version":1,"small":{"type":"text","content":"b"}}""")
        settle()
        assertEquals(setOf(a, b), mirrored().getJSONObject("groups").keys().asSequence().toSet())
        assertEquals("b", watch.maps().getValue(b).text("config:w")?.let { JSONObject(it).getJSONObject("small").getString("content") })

        // A running activity is posted (its notification shown); a bare prefs record is not.
        shadowOf(ctx as android.app.Application).grantPermissions(android.Manifest.permission.POST_NOTIFICATIONS)
        assertTrue(ActivityNotifications.post(ctx, JSONObject("""{"id":"run","title":"Run"}"""), a))
        settle()
        val run = mirrored().getJSONObject("activities").getJSONObject("run").getString("state")
        assertEquals("Run", JSONObject(WidgetCodec.text(run)).getString("title"))
        assertEquals(setOf("run"), surfaces.activitySnapshots.last().keys)

        Secrets.setWatchEnabled(ctx, true)
        Secrets.put(ctx, a, "TOKEN", "v")
        settle()
        assertNotNull(WearWire.storedExtras(watch.maps().getValue(a)).secretsRev)

        PhoneRuntime.stop()
        assertNull(WearHooks.status)
    }

    /**
     * Given a running runtime and no WebView, when the watch taps and the request reaches the
     * service, then the tap is in `pending_actions` once and the reply acks it (nothing
     * pending on the watch); when the request is lost and the outbox item arrives later (and
     * twice), then the second tap is applied once, with no notify while no WebView is there.
     */
    @Test
    fun outboxThroughTheService() {
        write(a, "config:w" to """{"version":1,"state":{"n":0}}""")
        start()
        settle()
        watch.tap(Placement(a, "w", null), JSONObject().put("action", "one"))
        settle()
        assertEquals(1, pending(a).length())
        assertEquals(0, watch.status().getInt("pending"))
        assertTrue(logs.any { it.startsWith("phone: outbox received group=$a") && "via=request" in it })

        val notified = mutableListOf<String>()
        net.dropNext("request")
        net.duplicateNext("data")
        watch.tap(Placement(a, "w", null), JSONObject().put("action", "two"))
        settle()
        assertEquals(listOf("one", "two"), (0 until pending(a).length()).map { WireJson.obj(pending(a).getJSONObject(it).optString("payload"))?.opt("action") })
        assertEquals(0, watch.status().getInt("pending"))
        assertTrue(notified.isEmpty())

        WearHooks.pendingActions = { notified += it }
        watch.tap(Placement(a, "w", null), JSONObject().put("action", "three"))
        settle()
        assertEquals(listOf(a), notified)
    }

    /**
     * Given `watchSecrets` on, a listed host, a stored secret and a widget whose source names
     * it, when the watch sees the revision, then its secrets request is answered through the
     * service and it stores the value; with the opt-in turned off, the watch deletes it.
     */
    @Test
    fun secretsThroughTheService() {
        Secrets.setHosts(ctx, listOf("api.example.com"))
        Secrets.setWatchEnabled(ctx, true)
        Secrets.put(ctx, a, "TOKEN", "s3cret")
        write(a, "config:w" to """{"version":1,"source":{"url":"https://api.example.com/x","headers":{"Authorization":"Bearer {{secret.TOKEN}}"}},"small":{"type":"text","content":"x"}}""")
        start()
        settle()
        assertEquals("s3cret", watchSecrets.get(a, "TOKEN"))
        assertEquals(listOf("api.example.com"), watchSecrets.hosts(a))
        assertTrue(net.everPut.none { "s3cret" in it })

        Secrets.setWatchEnabled(ctx, false)
        settle()
        assertNull(watchSecrets.get(a, "TOKEN"))
    }
}
