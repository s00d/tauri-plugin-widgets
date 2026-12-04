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

    /** Given a resolved layout with `set` taps and state-bound toggles, when it composes on the Glance tree, then taps carry action / payload / `set`, a `url`-only tap starts its activity, and toggles follow state. */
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
            actionParametersOf(ACTION_KEY to "go", PAYLOAD_KEY to "1", URL_KEY to "", SET_KEY to """{"n":"${'$'}inc"}"""),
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

    /** Given an active config, when the app applies configs repeatedly, then previews are published only when their inputs (config incl. `preview`, bundled file) change, and a rate-limited publish is retried on the next apply. */
    @Test
    fun pickerPreviewsPublishOncePerInputChange() {
        WidgetStoreKeys.metaPrefs(c).edit()
            .putString(WidgetStoreKeys.KEY_ACTIVE_GROUP, "g.fp")
            .putString(WidgetStoreKeys.KEY_ACTIVE_WIDGET_ID, "fw")
            .commit()
        val prefs = c.getSharedPreferences("g.fp", Context.MODE_PRIVATE)
        fun store(preview: String) = prefs.edit().putString("config:fw", """{"preview":{"t":"$preview"},"small":{"type":"text","content":"{{data.t}}"}}""").commit()
        var calls = 0
        var accept = true
        fun apply() = PreviewFingerprint.publishIfChanged(c) { calls++; accept }

        // 1. First apply publishes; the same inputs again do not.
        store("a")
        assertTrue(apply()); assertEquals(1, calls)
        assertFalse(apply()); assertEquals(1, calls)

        // 2. A changed `preview` layer publishes again.
        store("b")
        assertTrue(apply()); assertEquals(2, calls)

        // 3. Rate-limited: not published, so the next apply tries again.
        store("c")
        accept = false
        assertFalse(apply()); assertEquals(3, calls)
        accept = true
        assertTrue(apply()); assertEquals(4, calls)
        assertFalse(apply()); assertEquals(4, calls)

        // 4. The fingerprint covers every input: config, bundled bytes, sizes.
        val sizes = TauriGlanceWidget.PREVIEW_SIZES
        val base = PreviewFingerprint.of("{}", null, sizes)
        assertEquals(base, PreviewFingerprint.of("{}", null, sizes))
        assertNotEquals(base, PreviewFingerprint.of("{ }", null, sizes))
        assertNotEquals(base, PreviewFingerprint.of("{}", ByteArray(0), sizes))
        assertNotEquals(base, PreviewFingerprint.of("{}", null, sizes.take(1)))
    }
}
