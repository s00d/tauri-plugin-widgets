package git.s00d.widgets

import android.content.Context
import android.graphics.Bitmap
import androidx.glance.ImageProvider
import kotlin.math.sqrt

/**
 * Bitmap bytes one widget composition may still put into its RemoteViews.
 *
 * AppWidgetManager rejects RemoteViews whose bitmaps exceed 1.5 × screen w × h × 4 bytes
 * ("Widget could not be drawn"); SizeMode.Exact sends one composition per launcher size,
 * so each gets [SIZES]th of that, less a margin. Owned by the render root, shared by
 * reference through [RenderScope]; a bitmap over the remaining bytes is downsampled to fit.
 */
internal class BitmapBudget(limitBytes: Long) {
    var remaining: Long = limitBytes
        private set

    fun fit(bmp: Bitmap): Bitmap {
        val bytes = bmp.allocationByteCount.toLong()
        if (bytes <= remaining) {
            remaining -= bytes
            return bmp
        }
        // Scaled to what is left, never above it (a floor let every later image add its own
        // bytes past the cap); with nothing left, 1 × 1.
        val k = sqrt(remaining.toDouble() / bytes)
        val w = (bmp.width * k).toInt().coerceAtLeast(1)
        val h = (bmp.height * k).toInt().coerceAtLeast(1)
        val out = Bitmap.createScaledBitmap(bmp, w, h, true)
        remaining = (remaining - out.allocationByteCount).coerceAtLeast(0)
        return out
    }

    fun provider(bmp: Bitmap): ImageProvider = ImageProvider(fit(bmp))

    companion object {
        // ponytail: portrait + landscape is what launchers send; read OPTION_APPWIDGET_SIZES
        // if a host ever sends more.
        private const val SIZES = 2
        private const val MARGIN = 0.9

        /** The system cap for this screen (AppWidgetServiceImpl: 6 × w × h). */
        fun systemLimit(context: Context): Long {
            val m = context.resources.displayMetrics
            return 6L * m.widthPixels * m.heightPixels
        }

        fun forScreen(context: Context) = BitmapBudget((systemLimit(context) * MARGIN / SIZES).toLong())
    }
}
