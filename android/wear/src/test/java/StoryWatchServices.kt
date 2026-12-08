package git.s00d.widgets

import android.graphics.Bitmap
import androidx.wear.tiles.TileService
import com.google.android.gms.wearable.CapabilityInfo
import com.google.android.gms.wearable.Node
import git.s00d.widgets.wear.Blobs
import git.s00d.widgets.wear.TauriTileService
import git.s00d.widgets.wear.TauriWearWatchService
import git.s00d.widgets.wear.WatchRuntime
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.ByteArrayOutputStream
import java.util.concurrent.Executor

/** The watch's Data Layer entry points ([TauriWearWatchService]) over the runtime and a fake phone. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class StoryWatchServices {
    private val a = "group.e2e.a"
    private val inline = Executor { it.run() }
    private lateinit var rig: WearRig
    private lateinit var runtime: WatchRuntime.Running
    private lateinit var service: TauriWearWatchService
    private val updates = mutableListOf<Class<out TileService>>()

    @Before
    fun setUp() {
        rig = WearRig("w")
        runtime = WatchRuntime.start(rig.ctx, rig.net.link("w"), inline, rig.clock::now) { rig.logs += "w: $it" }
        WatchRuntime.updater = { _, k -> updates += k }
        service = Robolectric.buildService(TauriWearWatchService::class.java).create().get()
        rig.net.onData["w"] = { items -> service.received(items) }
        rig.net.onCapability["w"] = {}
    }

    @After
    fun tearDown() {
        WatchRuntime.updater = { c, k -> TileService.getUpdater(c).requestUpdate(k) }
    }

    private fun png(): ByteArray {
        val b = Bitmap.createBitmap(4, 4, Bitmap.Config.ARGB_8888).apply { eraseColor(0xFF00FF00.toInt()) }
        return ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
    }

    /** Given the phone mirrors a group, when the item reaches the watch service, then the replica holds it and every tile is asked to update. */
    @Test
    fun dataChangedAppliesAndRequestsTiles() {
        rig.write(a, "config:w" to """{"version":1,"small":{"type":"text","content":"hi"}}""")
        rig.settle()
        assertEquals(listOf(a), runtime.mirror.groups())
        assertEquals("""{"version":1,"small":{"type":"text","content":"hi"}}""", runtime.mirror.maps().getValue(a).text("config:w"))
        assertTrue(updates.contains(TauriTileService::class.java))
    }

    /** Given a config with a stored image, when the phone sends the blob, then the watch stores it under its sha and the tiles update again. */
    @Test
    fun blobItemsAreFetched() {
        val bytes = png()
        rig.sourceBytes[Blobs.IMAGE_ASSET + "logo|$a"] = bytes
        rig.write(a, "config:w" to """{"version":1,"small":{"type":"image","asset":"logo"}}""")
        rig.settle()
        val sha = runtime.blobs.shas().single()
        assertTrue(runtime.blobs.has(sha))
        assertTrue(rig.logs.any { it.startsWith("w: blob stored sha=$sha") })
        assertTrue(updates.size >= 2)
    }

    /** Given items the watch missed (no data event), when the phone app's capability changes, then the service reads the mirror again. */
    @Test
    fun capabilityChangeReadsTheMirror() {
        rig.net.onData["w"] = {}
        rig.write(a, "config:w" to """{"version":1}""")
        rig.settle()
        assertEquals(emptyList<String>(), runtime.mirror.groups())
        service.onCapabilityChanged(object : CapabilityInfo {
            override fun getName() = "tauri_widgets_phone"
            override fun getNodes(): Set<Node> = emptySet()
        })
        assertEquals(listOf(a), runtime.mirror.groups())
    }
}
