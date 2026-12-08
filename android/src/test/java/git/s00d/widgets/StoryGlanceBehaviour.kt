package git.s00d.widgets

import android.content.Context
import androidx.glance.action.actionParametersOf
import androidx.glance.appwidget.testing.unit.assertHasRunCallbackClickAction
import androidx.glance.appwidget.testing.unit.assertHasStartActivityClickAction
import androidx.glance.appwidget.testing.unit.assertIsChecked
import androidx.glance.appwidget.testing.unit.assertIsNotChecked
import androidx.glance.appwidget.testing.unit.GlanceAppWidgetUnitTest
import androidx.glance.appwidget.testing.unit.runGlanceAppWidgetUnitTest
import androidx.glance.testing.unit.hasText
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import kotlin.time.Duration

/** `glance-appwidget-testing`: what a tap sends and what a toggle shows, on the Glance tree. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [24, 26, 31, 34, 35])
class StoryGlanceBehaviour {
    private val c: Context get() = ApplicationProvider.getApplicationContext()

    /**
     * The Glance test environment composes on its own TestScope and `onNode` only runs what is
     * queued there, so nothing here waits on another thread. Its default 2 s timeout is a
     * wall-clock budget for that CPU work alone (a loaded machine fails it): none here.
     */
    private fun glanceTest(block: GlanceAppWidgetUnitTest.() -> Unit) = runGlanceAppWidgetUnitTest(Duration.INFINITE, block)

    /** Given a resolved layout with `set` taps and state-bound toggles, when it composes on the Glance tree, then taps carry action / `set` (a button `payload` is not in the contract: dropped, as on Apple and desktop), a `url`-only tap starts its activity, and toggles follow state. */
    @Test
    fun tapsAndTogglesOnTheGlanceTree() = glanceTest {
        val el = Resolve.resolve(
            JSONObject(
                """{"small":{"type":"vstack","children":[
                  {"type":"button","label":"Go","action":"go","payload":"1","set":{"n":"${'$'}inc"}},
                  {"type":"link","label":"Tab B","set":{"tab":"b"}},
                  {"type":"button","label":"Reload","refresh":"source"},
                  {"type":"link","label":"Open","url":"myapp://orders/7"},
                  {"type":"toggle","variant":"checkbox","label":"Milk","bind":{"isOn":"state.milk"},"set":{"milk":"${'$'}toggle"}},
                  {"type":"toggle","variant":"checkbox","label":"Eggs","bind":{"isOn":"state.eggs"},"set":{"eggs":"${'$'}toggle"}}
                ]}}""",
            ),
            Resolve.Context(0, "en", state = JSONObject("""{"milk":true}""")),
        ).getJSONObject("small")
        setContext(c)
        provideComposable { RenderElement(c, el) }
        onNode(hasText("Go")).assertHasRunCallbackClickAction<WidgetActionCallback>(
            actionParametersOf(ACTION_KEY to "go", PAYLOAD_KEY to "", URL_KEY to "", SET_KEY to """{"n":"${'$'}inc"}"""),
        )
        // `set` only: still clickable.
        onNode(hasText("Tab B")).assertHasRunCallbackClickAction<WidgetActionCallback>(
            actionParametersOf(ACTION_KEY to "", PAYLOAD_KEY to "", URL_KEY to "", SET_KEY to """{"tab":"b"}"""),
        )
        // `refresh: "source"` only (ADR 0008 §5): clickable, carries the refresh key.
        onNode(hasText("Reload")).assertHasRunCallbackClickAction<WidgetActionCallback>(
            actionParametersOf(ACTION_KEY to "", PAYLOAD_KEY to "", URL_KEY to "", SET_KEY to "", REFRESH_KEY to "source"),
        )
        // A `url`-only tap starts the activity itself (Glance: no `startActivity` from a callback).
        onNode(hasText("Open")).assertHasStartActivityClickAction(
            android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("myapp://orders/7")),
        )
        onNode(hasText("Milk")).assertIsChecked()
        // No state for it: unchecked.
        onNode(hasText("Eggs")).assertIsNotChecked()
    }

    /** Given a stored active config with `state` and `data`, when the generated preview composes, then it shows both filled in. */
    @Test
    fun generatedPreviewUsesStoredConfigDataAndState() = glanceTest {
        WidgetStoreKeys.metaPrefs(c).edit()
            .putString(WidgetStoreKeys.KEY_ACTIVE_GROUP, "g.prev")
            .putString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, "pw")
            .commit()
        c.getSharedPreferences("g.prev", Context.MODE_PRIVATE).edit().putString(
            "config:pw",
            """{"state":{"n":2},"data":{"x":"ok"},"small":{"type":"text","content":"N={{state.n}} {{data.x}}"}}""",
        ).commit()
        setContext(c)
        provideComposable { WidgetPreview(c, "small") }
        onNode(hasText("N=2 ok")).assertExists()
    }

    /** Given no stored config but a bundled default with a `preview` layer, when the generated preview composes, then it draws the bundled layout with the preview data. */
    @Test
    fun generatedPreviewDrawsTheBundledDefaultWithPreviewData() = glanceTest {
        WidgetStoreKeys.metaPrefs(c).edit()
            .putString(WidgetStoreKeys.KEY_ACTIVE_GROUP, "g.bundle")
            .putString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, "bw")
            .commit()
        val bundle = """{"widgets":{"bw":{"data":{"t":"real"},"preview":{"t":"sample"},"small":{"type":"text","content":"T={{data.t}}"}}}}"""
        setContext(c)
        provideComposable { WidgetPreview(c, "small", bundle.toByteArray()) }
        onNode(hasText("T=sample")).assertExists()
    }

    /**
     * Given an active config, when the app applies configs repeatedly (a live preset every
     * tick), then previews are published only when their shape (layout, `preview` layer,
     * bundled file) changes, at most once per gap: a change inside the gap is deferred to
     * its end, and a rate-limited publish waits for the gap too.
     */
    @Test
    fun pickerPreviewsPublishOncePerShapeChange() {
        WidgetStoreKeys.metaPrefs(c).edit()
            .putString(WidgetStoreKeys.KEY_ACTIVE_GROUP, "g.fp")
            .putString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, "fw")
            .commit()
        val prefs = c.getSharedPreferences("g.fp", Context.MODE_PRIVATE)
        fun store(preview: String, value: Int = 0, rows: Int = 1) {
            val kids = (0 until rows).joinToString(",") { """{"type":"text","content":"cpu $value%","color":"#${"%06x".format(value)}"}""" }
            prefs.edit().putString(
                "config:fw",
                """{"preview":{"t":"$preview"},"small":{"type":"vstack","children":[$kids,{"type":"chart","data":[$value,1,2]}]}}""",
            ).commit()
        }
        val gap = PreviewFingerprint.GAP_MS
        val t0 = 1_000_000_000L
        var calls = 0
        var accept = true
        val deferred = mutableListOf<Long>()
        fun apply(now: Long) = PreviewFingerprint.publishIfChanged(c, now, defer = { deferred += it }) { calls++; accept }

        // 1. First apply publishes; the same inputs again do not.
        store("a")
        assertTrue(apply(t0)); assertEquals(1, calls)
        assertFalse(apply(t0 + 1)); assertEquals(1, calls)

        // 2. A live tick: new text, color and chart values every second, same shape: never published.
        for (tick in 1..60) {
            store("a", value = tick)
            assertFalse(apply(t0 + tick * 1_000L))
        }
        assertEquals(1, calls); assertTrue(deferred.isEmpty())

        // 3. A shape change inside the gap is deferred to its end, then published once.
        store("a", rows = 2)
        assertFalse(apply(t0 + 60_000L)); assertEquals(1, calls)
        assertEquals(listOf(gap - 60_000L), deferred)
        store("b", rows = 2)
        assertFalse(apply(t0 + 120_000L)); assertEquals(1, calls)
        assertTrue(apply(t0 + gap)); assertEquals(2, calls)
        assertFalse(apply(t0 + gap + 1)); assertEquals(2, calls)

        // 4. Rate-limited: the attempt counts, the retry waits for the gap.
        store("c", rows = 2)
        accept = false
        assertFalse(apply(t0 + 2 * gap)); assertEquals(3, calls)
        // …and queues its own retry a gap later (else it waited for the next config change).
        assertEquals(gap, deferred.last())
        accept = true
        assertFalse(apply(t0 + 2 * gap + 60_000L)); assertEquals(3, calls)
        assertTrue(apply(t0 + 3 * gap)); assertEquals(4, calls)

        // 5. The fingerprint covers the shape, the bundled bytes and the sizes; not values.
        val sizes = TauriGlanceWidget.PREVIEW_SIZES
        val one = """{"small":{"type":"text","content":"a"}}"""
        val base = PreviewFingerprint.of(one, null, sizes)
        assertEquals(base, PreviewFingerprint.of("""{ "small": {"content":"b", "type":"text"} }""", null, sizes))
        assertNotEquals(base, PreviewFingerprint.of("""{"small":{"type":"image","content":"a"}}""", null, sizes))
        assertNotEquals(base, PreviewFingerprint.of("""{"preview":{"t":1},"small":{"type":"text","content":"a"}}""", null, sizes))
        assertNotEquals(
            PreviewFingerprint.of("""{"preview":{"t":1}}""", null, sizes),
            PreviewFingerprint.of("""{"preview":{"t":2}}""", null, sizes),
        )
        assertNotEquals(base, PreviewFingerprint.of(one, ByteArray(0), sizes))
        assertNotEquals(base, PreviewFingerprint.of(one, null, sizes.take(1)))
    }

    /** Given three picker sizes whose first publish fails, when previews are published, then every size is still sent and the result is a failure (`all` stopped at the first). */
    @Test
    @Config(sdk = [35])
    fun everyPickerSizeIsPublishedWhenOneFails() {
        val sent = mutableListOf<Int>()
        assertFalse(WidgetPreviews.every(listOf(1, 2, 3)) { sent += it; it != 1 })
        assertEquals(listOf(1, 2, 3), sent)
        assertTrue(WidgetPreviews.every(listOf(1, 2)) { true })
    }

    /** Given a preview attempt running in the worker, when a config change inside the gap asks for one, then an attempt is still queued after the running one (KEEP counted the running attempt and dropped it). */
    @Test
    @Config(sdk = [35])
    fun changeDuringARunningAttemptQueuesAnother() {
        androidx.work.testing.WorkManagerTestInitHelper.initializeTestWorkManager(c)
        val wm = androidx.work.WorkManager.getInstance(c)
        WidgetStoreKeys.metaPrefs(c).edit().putLong(PreviewFingerprint.ATTEMPT_KEY, System.currentTimeMillis()).commit()
        wm.enqueueUniqueWork(
            WidgetPreviews.WORK,
            androidx.work.ExistingWorkPolicy.REPLACE,
            androidx.work.OneTimeWorkRequestBuilder<ChangeWhileRunning>().build(),
        ).result.get()
        val infos = wm.getWorkInfosForUniqueWork(WidgetPreviews.WORK).get()
        assertTrue("ran: $infos", ChangeWhileRunning.ran)
        assertTrue("an attempt queued after it: $infos", infos.any { it.state == androidx.work.WorkInfo.State.ENQUEUED })
    }
}

/** A preview attempt that is running when the app changes the config (publish inside the gap). */
class ChangeWhileRunning(context: Context, params: androidx.work.WorkerParameters) : androidx.work.Worker(context, params) {
    override fun doWork(): Result {
        ran = true
        WidgetPreviews.publish(applicationContext)
        return Result.success()
    }

    companion object {
        @Volatile var ran = false
    }
}
