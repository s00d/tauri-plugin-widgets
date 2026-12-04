package git.s00d.widgets

import android.graphics.Bitmap
import android.os.Parcel
import android.util.Base64
import android.widget.RemoteViews
import org.json.JSONObject
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.ByteArrayOutputStream

/** The RemoteViews each corpus case sends to the launcher fit one Binder transaction. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "w411dp-h891dp-xxhdpi")
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class CorpusParcel {
    /** (parcel bytes without bitmap pixels, bitmap bytes) of what [json] sends to the launcher. */
    private fun measure(json: String, size: String): Pair<Int, Int> {
        val rv = RenderHarness.render(json, size).remoteViews
        // Hidden API: the bitmap bytes AppWidgetService checks against its memory limit.
        val bitmaps = (RemoteViews::class.java.getMethod("estimateMemoryUsage").invoke(rv) as Number).toInt()
        val p = Parcel.obtain()
        try {
            rv.writeToParcel(p, 0)
            // Robolectric writes pixels inline; a device moves them to ashmem (Bitmap blobs).
            return (p.dataSize() - bitmaps) to bitmaps
        } finally {
            p.recycle()
        }
    }

    /** A [px]-square PNG as an inline `data` image (flat: the parcel holds the decoded pixels anyway). */
    private fun inlinePng(px: Int): String {
        val bmp = Bitmap.createBitmap(px, px, Bitmap.Config.ARGB_8888).apply { eraseColor(0xFF3366CC.toInt()) }
        val out = ByteArrayOutputStream()
        bmp.compress(Bitmap.CompressFormat.PNG, 100, out)
        return Base64.encodeToString(out.toByteArray(), Base64.NO_WRAP)
    }

    /** Given every corpus case and inline images up to 4096 px, when each composes, then its RemoteViews parcel stays under [BUDGET] and its bitmaps under [BITMAP_BUDGET]. */
    @Test
    fun everyCaseFitsOneTransaction() {
        val cases = CorpusGeometry.collectCases().map { (id, file, size) -> Triple("$id[$size]", file.readText(), size) }
        val images = listOf(64, 1024, 4096).flatMap { px ->
            val img = JSONObject().put("type", "image").put("data", inlinePng(px))
            listOf(
                Triple("inline ${px}px size 32", JSONObject().put("large", JSONObject(img.toString()).put("size", 32)).toString(), "large"),
                Triple("inline ${px}px fill", JSONObject().put("large", JSONObject(img.toString()).put("contentMode", "fill")).toString(), "large"),
            )
        }
        val sizes = (cases + images).map { (name, json, size) -> name to measure(json, size) }
        println("parcel / bitmap bytes: " + sizes.joinToString { "${it.first}=${it.second.first}/${it.second.second}" })
        val over = sizes.filter { it.second.first > BUDGET }
        assertTrue("parcel over $BUDGET bytes: $over", over.isEmpty())
        val heavy = sizes.filter { it.second.second > BITMAP_BUDGET }
        assertTrue("bitmaps over $BITMAP_BUDGET bytes: $heavy", heavy.isEmpty())
    }

    companion object {
        /**
         * Binder's buffer is 1 MiB per process, shared by every transaction in flight;
         * `TransactionTooLargeException` hits far below it under load. Half of it per update.
         */
        const val BUDGET = 512 * 1024

        /**
         * AppWidgetService rejects an update whose bitmaps exceed 1.5 × display w × h × 4 bytes;
         * a 720×1280 phone is the floor.
         */
        const val BITMAP_BUDGET = (1.5 * 720 * 1280 * 4).toInt()
    }
}
