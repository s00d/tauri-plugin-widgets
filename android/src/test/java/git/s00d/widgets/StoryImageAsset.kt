package git.s00d.widgets

import android.content.Context
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config

/** Image `asset`: an app drawable looked up by name; missing → `data` / `url` as before. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [23, 26, 31, 34, 35])
class StoryImageAsset {
    private val c: Context get() = ApplicationProvider.getApplicationContext()

    /** Given asset names in iOS spelling, when the drawable is looked up, then case and `-` map to Android's resource name and unknown / blank names find none. */
    @Test
    fun assetNameMapsToDrawable() {
        assertEquals(R.drawable.tauri_widget_surface, assetDrawableId(c, "tauri_widget_surface"))
        assertEquals(R.drawable.tauri_widget_surface, assetDrawableId(c, "Tauri-Widget-Surface"))
        assertEquals(0, assetDrawableId(c, "no_such_asset"))
        assertEquals(0, assetDrawableId(c, " "))
    }

    /** Given images with an asset, when the provider is chosen, then a found drawable wins, a missing one falls back to `data`, and nothing at all gives no provider. */
    @Test
    fun missingAssetFallsBackToData() {
        val png = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg=="
        val found = imageProviderFromElement(c, JSONObject("""{"type":"image","asset":"tauri_widget_surface","data":"$png"}"""))
        assertEquals("AndroidResourceImageProvider", found?.javaClass?.simpleName)
        val fallback = imageProviderFromElement(c, JSONObject("""{"type":"image","asset":"missing","data":"$png"}"""))
        assertNotNull(fallback)
        assertEquals("BitmapImageProvider", fallback?.javaClass?.simpleName)
        assertNull(imageProviderFromElement(c, JSONObject("""{"type":"image","asset":"missing"}""")))
    }
}
