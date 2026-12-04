package git.s00d.widgets

import android.content.Context
import android.graphics.Bitmap
import android.graphics.Color
import android.util.Base64
import androidx.glance.ImageProvider
import androidx.test.core.app.ApplicationProvider
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream
import java.io.File

/** Image `asset`: an app drawable looked up by name; missing → `data` / `url` as before. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [24, 26, 31, 34, 35])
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

    /** Given a 2048 px photo as `data` and as an image store file, when a 24 dp and a 200 dp image draw it, then each bitmap is decoded for its own size (short side between the size in px and twice it), not at a fixed 1024 px; a stored key reads like `data`. */
    @Test
    @Config(sdk = [34])
    @GraphicsMode(GraphicsMode.Mode.NATIVE)
    fun imagesDecodeAtTheirDrawnSize() {
        val photo = Bitmap.createBitmap(2048, 2048, Bitmap.Config.ARGB_8888).apply { eraseColor(Color.RED) }
        val png = ByteArrayOutputStream().also { photo.compress(Bitmap.CompressFormat.PNG, 100, it) }.toByteArray()
        val uri = "data:image/png;base64," + Base64.encodeToString(png, Base64.NO_WRAP)
        val dir = ImageStore.dir(c).apply { mkdirs() }
        File(dir, "photo").writeBytes(png)
        try {
            for (size in listOf(24, 200)) {
                val px = dpToPx(c, size.toFloat())
                for (el in listOf("""{"type":"image","size":$size,"data":"$uri"}""", """{"type":"image","size":$size,"asset":"Photo"}""")) {
                    val bmp = bitmapOf(imageProviderFromElement(c, JSONObject(el)))
                    val short = minOf(bmp.width, bmp.height)
                    assertTrue("size $size: decoded ${bmp.width}x${bmp.height} for $px px", short in px until 2 * px)
                }
            }
        } finally {
            dir.deleteRecursively()
        }
    }

    private fun bitmapOf(p: ImageProvider?): Bitmap {
        assertNotNull(p)
        val f = p!!.javaClass.declaredFields.first { Bitmap::class.java.isAssignableFrom(it.type) }
        f.isAccessible = true
        return f.get(p) as Bitmap
    }
}
