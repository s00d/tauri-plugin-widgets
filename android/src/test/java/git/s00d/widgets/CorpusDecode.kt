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
}
