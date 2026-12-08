package git.s00d.widgets

import android.content.ComponentName
import android.graphics.Bitmap
import androidx.wear.tiles.TileService
import androidx.wear.watchface.complications.data.ComplicationData
import androidx.wear.watchface.complications.data.ComplicationType
import androidx.wear.watchface.complications.data.LongTextComplicationData
import androidx.wear.watchface.complications.data.MonochromaticImageComplicationData
import androidx.wear.watchface.complications.data.NoDataComplicationData
import androidx.wear.watchface.complications.data.RangedValueComplicationData
import androidx.wear.watchface.complications.data.ShortTextComplicationData
import androidx.wear.watchface.complications.data.SmallImageComplicationData
import androidx.wear.watchface.complications.data.SmallImageType
import androidx.wear.watchface.complications.datasource.ComplicationDataSourceService
import androidx.wear.watchface.complications.datasource.ComplicationRequest
import git.s00d.widgets.wear.Blobs
import git.s00d.widgets.wear.ComplicationSurface
import git.s00d.widgets.wear.Placement
import git.s00d.widgets.wear.TauriComplicationService
import git.s00d.widgets.wear.TauriComplicationTapReceiver
import git.s00d.widgets.wear.WatchApp
import git.s00d.widgets.wear.WatchRuntime
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream
import java.time.Instant
import java.util.concurrent.Executor

/** The complication data source (ADR 0014 §5.3) over the watch runtime and a fake phone. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class StoryComplication {
    private val a = "group.e2e.a"
    private lateinit var rig: WearRig
    private lateinit var runtime: WatchRuntime.Running
    private lateinit var service: TauriComplicationService
    private val updated = mutableListOf<ComponentName>()

    private val full = """{"version":1,"small":{"type":"text","content":"x"},"data":{"temp":18},"state":{"on":false},
        |"complication":{"text":"{{data.temp}}°","title":"Oslo","value":"{{data.temp}}","min":0,"max":40,
        |"icon":{"systemName":"cloud.sun"},"tap":{"set":{"on":"${'$'}toggle"}}}}""".trimMargin()

    @Before
    fun setUp() {
        rig = WearRig("w")
        runtime = WatchRuntime.start(rig.ctx, rig.net.link("w"), Executor { it.run() }, rig.clock::now) { rig.logs += "w: $it" }
        rig.useWatch("w", runtime.mirror)
        WatchRuntime.updater = { _, _ -> }
        WatchRuntime.complicationUpdater = { _, k -> updated += k }
        service = Robolectric.buildService(TauriComplicationService::class.java).create().get()
    }

    @After
    fun tearDown() {
        WatchRuntime.updater = { c, k -> TileService.getUpdater(c).requestUpdate(k) }
        WatchRuntime.complicationUpdater = { c, k ->
            androidx.wear.watchface.complications.datasource.ComplicationDataSourceUpdateRequester.create(c, k).requestUpdateAll()
        }
    }

    private fun request(id: Int, type: ComplicationType): ComplicationData {
        var out: ComplicationData? = null
        service.onComplicationRequest(ComplicationRequest(id, type, false), object : ComplicationDataSourceService.ComplicationRequestListener {
            override fun onComplicationData(complicationData: ComplicationData?) {
                out = complicationData
            }
        })
        return out!!
    }

    private fun text(c: androidx.wear.watchface.complications.data.ComplicationText?) =
        c?.getTextAt(rig.ctx.resources, Instant.EPOCH)?.toString()

    private fun write(vararg kv: Pair<String, String?>) {
        rig.write(a, *kv)
        rig.settle()
    }

    /** Given a placement with a full slot and mirrored data, when each type is requested, then each is built from the slot (data from the store over the config's). */
    @Test
    fun eachTypeFromTheSlot() {
        write("config:w" to full, "data:w" to """{"temp":21}""")
        val short = request(1, ComplicationType.SHORT_TEXT) as ShortTextComplicationData
        assertEquals("21°", text(short.text))
        assertEquals("Oslo", text(short.title))
        assertTrue(short.monochromaticImage != null)
        assertEquals("21°", text((request(1, ComplicationType.LONG_TEXT) as LongTextComplicationData).text))
        val ranged = request(1, ComplicationType.RANGED_VALUE) as RangedValueComplicationData
        assertEquals(21f, ranged.value)
        assertEquals(40f, ranged.max)
        assertTrue(request(1, ComplicationType.MONOCHROMATIC_IMAGE) is MonochromaticImageComplicationData)
        assertEquals(SmallImageType.ICON, (request(1, ComplicationType.SMALL_IMAGE) as SmallImageComplicationData).smallImage.type)
    }

    /** Given a slot without value or icon, or no slot at all, when the types that need them are requested, then they have no data. */
    @Test
    fun missingFieldsAreNoData() {
        write("config:w" to """{"version":1,"small":{"type":"text","content":"x"},"complication":{"text":"hi","value":"{{data.none}}"}}""")
        assertTrue(request(1, ComplicationType.SHORT_TEXT) is ShortTextComplicationData)
        assertTrue(request(1, ComplicationType.RANGED_VALUE) is NoDataComplicationData)
        assertTrue(request(1, ComplicationType.MONOCHROMATIC_IMAGE) is NoDataComplicationData)
        assertTrue(request(1, ComplicationType.SMALL_IMAGE) is NoDataComplicationData)
        write("config:w" to """{"version":1,"small":{"type":"text","content":"x"}}""")
        assertTrue(request(1, ComplicationType.SHORT_TEXT) is NoDataComplicationData)
    }

    /** Given two placements with slots, when one slot selects the second (the picker), then that slot shows it, another unselected slot shows the first with a slot, and deactivation drops the selection. */
    @Test
    fun selectionPerInstance() {
        write(
            "config:a1" to """{"version":1,"small":{"type":"text","content":"x"}}""",
            "config:b1" to """{"version":1,"complication":{"text":"first"}}""",
            "config:c1" to """{"version":1,"complication":{"text":"second"}}""",
        )
        runtime.mirror.select(ComplicationSurface.SURFACE, 7, Placement(a, "c1", null))
        assertEquals("second", text((request(7, ComplicationType.SHORT_TEXT) as ShortTextComplicationData).text))
        assertEquals("first", text((request(8, ComplicationType.SHORT_TEXT) as ShortTextComplicationData).text))
        service.onComplicationDeactivated(7)
        assertNull(runtime.mirror.selection(ComplicationSurface.SURFACE, 7))
        assertEquals("first", text((request(7, ComplicationType.SHORT_TEXT) as ShortTextComplicationData).text))
    }

    /** Given a slot with a toggle tap, when the tap's intent reaches the receiver, then the replica flips at once and the phone gets the envelope; a slot without tap opens the watch app at its placement. */
    @Test
    fun tapThroughTheReceiver() {
        write("config:w" to full, "config:plain" to """{"version":1,"complication":{"text":"p"}}""")
        runtime.mirror.select(ComplicationSurface.SURFACE, 1, Placement(a, "w", null))
        val pi = request(1, ComplicationType.SHORT_TEXT).tapAction!!
        val intent = shadowOf(pi).savedIntent
        assertEquals(ComplicationSurface.TAP_SCHEME, intent.data!!.scheme)
        assertEquals(TauriComplicationTapReceiver::class.java.name, intent.component!!.className)
        TauriComplicationTapReceiver().onReceive(rig.ctx, intent)
        val state = WidgetStoreKeys.readState({ runtime.mirror.maps().getValue(a).text(it) }, "w", null, JSONObject("""{"on":false}""")) as JSONObject
        assertEquals(true, state.opt("on"))
        rig.settle()
        assertEquals(1, rig.pending(a).size)

        runtime.mirror.select(ComplicationSurface.SURFACE, 2, Placement(a, "plain", null))
        val open = shadowOf(request(2, ComplicationType.SHORT_TEXT).tapAction!!).savedIntent
        assertEquals(WatchApp.WATCH_ACTIVITY, open.component!!.className)
        assertEquals("$a|plain", open.getStringExtra(WatchApp.EXTRA_PLACEMENT))
    }

    /** Given an icon from the app's image store, when the blob reaches the watch, then the small image is that photo. */
    @Test
    fun storedImageIcon() {
        val b = Bitmap.createBitmap(8, 8, Bitmap.Config.ARGB_8888).apply { eraseColor(0xFFFF0000.toInt()) }
        rig.sourceBytes[Blobs.IMAGE_ASSET + "logo|$a"] = ByteArrayOutputStream().also { b.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        write("config:w" to """{"version":1,"complication":{"text":"x","icon":{"asset":"logo"}}}""")
        assertEquals(SmallImageType.PHOTO, (request(1, ComplicationType.SMALL_IMAGE) as SmallImageComplicationData).smallImage.type)
        assertTrue("a photo is no monochromatic glyph", request(1, ComplicationType.MONOCHROMATIC_IMAGE) is NoDataComplicationData)
        assertNull((request(1, ComplicationType.SHORT_TEXT) as ShortTextComplicationData).monochromaticImage)
    }

    /** Given the runtime, when the mirror changes, then every complication data source of the app (manifest) is asked to update. */
    @Test
    fun mirrorChangesUpdateEverySlot() {
        val me = ComponentName(rig.ctx, TauriComplicationService::class.java)
        assertEquals(listOf(me), WatchRuntime.complicationServices(rig.ctx))
        updated.clear()
        write("config:w" to full)
        assertTrue(updated.contains(me))
    }
}
