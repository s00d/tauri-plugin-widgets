package git.s00d.widgets

import android.content.Context
import android.util.Base64
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import java.io.File

/** Image read order (ADR 0008 §3): `tests/fixtures/images/asset-order.json`, the fixture Rust
 *  `corpus_images`, vitest `corpus_image_order` and Swift `CorpusImageOrder` read. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class CorpusImageOrder {
    private val c: Context get() = ApplicationProvider.getApplicationContext()

    /** Given each fixture case (the asset an app drawable or not, the store holding `storePng` under `logo` or not), when the image element picks its source, then it is the fixture's `expect`: drawable, else the store file (key in any case), else `data`, else `url`, else none. */
    @Test
    fun sharedFixture() {
        val doc = JSONObject(File(System.getProperty("fixtures.root") ?: "../tests/fixtures", "images/asset-order.json").readText())
        val storePng = Base64.decode(doc.getString("storePng"), Base64.DEFAULT)
        val cases = doc.getJSONArray("cases")
        val dir = ImageStore.dir(c)
        assertEquals(File(c.filesDir, "widget-images"), dir)
        for (i in 0 until cases.length()) {
            val case = cases.getJSONObject(i)
            dir.deleteRecursively()
            if (case.getBoolean("store")) {
                dir.mkdirs()
                File(dir, doc.getString("storeKey")).writeBytes(storePng)
            }
            val bundled = case.getBoolean("bundled")
            val drawable = { name: String -> if (bundled && name == "logo") R.drawable.tauri_widget_surface else 0 }
            val el = case.getJSONObject("element")
            val got = when (val src = imageSources(c, el, drawable).firstOrNull()) {
                is ImageSrc.Bundled -> "bundled"
                is ImageSrc.Store -> if (src.file.readBytes().contentEquals(storePng)) "store" else "store?"
                is ImageSrc.LocalPath -> "localPath"
                is ImageSrc.Data -> "data"
                is ImageSrc.Url -> "url"
                null -> "none"
            }
            assertEquals(case.getString("name"), case.getString("expect"), got)
        }
        dir.deleteRecursively()
        assertTrue(cases.length() >= 8)
    }
}
