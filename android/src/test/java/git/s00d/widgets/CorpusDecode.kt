package git.s00d.widgets

import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** Renderer-decoder vectors (`tests/fixtures/decode/`), the same files the Swift `CorpusDecode` and `tests/unit/corpus_decode.test.ts` run. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusDecode {
    /** Given every color string of the shared grammar corpus, when the Android decoder reads it, then it gets the canonical form, or nothing for an invalid one (the field's default). */
    @Test
    fun colors() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        val root = System.getProperty("fixtures.root") ?: "../tests/fixtures"
        val cases = JSONObject(File(root, "decode/colors.json").readText()).getJSONArray("cases")
        assertTrue(cases.length() > 0)
        for (i in 0 until cases.length()) {
            val c = cases.getJSONArray(i)
            val input = c.getString(0)
            val want = if (c.isNull(1)) null else c.getString(1)
            assertEquals(input, want, colorSpec(input))
            assertEquals(input, want == null, parseColor(ctx, input) == null)
        }
    }

    /** Given the same corpus, when a live-activity `tint` / segment color reads it, then it decodes
     *  by the same grammar (#RRGGBBAA alpha last, semantic names), and an invalid one is unset. */
    @Test
    fun activityColors() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        val root = System.getProperty("fixtures.root") ?: "../tests/fixtures"
        val cases = JSONObject(File(root, "decode/colors.json").readText()).getJSONArray("cases")
        for (i in 0 until cases.length()) {
            val c = cases.getJSONArray(i)
            val input = c.getString(0)
            val want = if (c.isNull(1)) null else c.getString(1)
            val got = ActivityNotifications.argb(ctx, input)
            when {
                want == null -> assertEquals(input, null, got)
                want.startsWith("#") -> {
                    val v = want.substring(1).toLong(16)
                    assertEquals(input, ((v and 0xFF) shl 24 or (v shr 8)).toInt(), got)
                }
                else -> assertTrue(input, got != null)
            }
        }
    }

    /** Given a `{light, dark}` pair with one invalid side, when the widget surface is pinned light or dark (an explicit background) or not pinned, then the pair is unset as a whole (the pinned path drew the valid side). */
    @Test
    fun adaptivePairWithAnInvalidSideIsUnset() {
        val ctx = ApplicationProvider.getApplicationContext<android.content.Context>()
        for (pair in listOf("""{"light":"#ffffff","dark":"red"}""", """{"light":"red","dark":"#000000"}""")) {
            for (pinned in listOf(null, false, true)) {
                WIDGET_SURFACE_DARK.set(pinned)
                try {
                    assertEquals("$pair pinned=$pinned", null, adaptiveColorProvider(ctx, JSONObject(pair)))
                } finally {
                    WIDGET_SURFACE_DARK.set(null)
                }
            }
        }
    }
}
