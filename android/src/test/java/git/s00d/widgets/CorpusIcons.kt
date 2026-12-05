package git.s00d.widgets

import android.graphics.Bitmap
import android.graphics.Color
import android.graphics.Paint
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode
import java.io.File

/** The shared SF → Material / emoji table `src/icons.rs` (desktop, Windows, Adaptive Cards) and its Kotlin mirror in GlanceIcons.kt. */
class CorpusIcons {
    private val entries: List<Triple<String, String, String>> by lazy {
        val repo = File(System.getProperty("fixtures.root") ?: "../tests/fixtures").absoluteFile.parentFile!!.parentFile!!
        val row = Regex("""^\s*\("([^"]+)", "([^"]+)", "([^"]+)"\),""")
        File(repo, "src/icons.rs").readLines().mapNotNull { row.find(it)?.destructured?.let { (s, m, e) -> Triple(s, m, e) } }
    }

    /** Given every row of `src/icons.rs`, when Android maps its SF name, then it draws the same Material ligature (font present) and the same glyph (no font) as the other ports. */
    @Test
    fun kotlinTableMatchesTheSharedOne() {
        assertTrue("rows parsed from src/icons.rs: ${entries.size}", entries.size > 100)
        val off = entries.filter { (sf, m, e) -> iconMaterialName(sf) != m || iconGlyph(sf) != e }
            .map { (sf, m, e) -> "$sf: material ${iconMaterialName(sf)} (shared $m), glyph ${iconGlyph(sf)} (shared $e)" }
        assertEquals("", off.joinToString("\n"))
    }
}

/** The bundled Material Symbols subset (scripts/sh/material-symbols-subset.sh) against the shared table. */
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [26, 34])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class CorpusMaterialSymbols {
    private val context get() = RuntimeEnvironment.getApplication()

    private fun names(): List<Pair<String, String>> {
        val repo = File(System.getProperty("fixtures.root") ?: "../tests/fixtures").absoluteFile.parentFile!!.parentFile!!
        val row = Regex("""^\s*\("([^"]+)", "([^"]+)", "([^"]+)"\),""")
        return File(repo, "src/icons.rs").readLines().mapNotNull { row.find(it)?.destructured?.let { (s, m, _) -> s to m } }
    }

    private fun ink(bmp: Bitmap): Int {
        val px = IntArray(bmp.width * bmp.height)
        bmp.getPixels(px, 0, bmp.width, 0, 0, bmp.width, bmp.height)
        return px.count { (it ushr 24) > 128 }
    }

    /** Given every row of the shared table, when Android resolves its SF name, then the subset font has its codepoint and a glyph with ink, and the glyph is not the emoji fallback. */
    @Test
    fun everyTableIconIsARealGlyph() {
        val codepoints = materialCodepoints(context)
        val faces = materialSymbolsTypefaces(context)!!
        val paint = Paint()
        val missing = names().filter { (sf, m) ->
            val cp = codepoints[m]
            paint.typeface = faces[if (isFilledSymbol(sf)) 1 else 0]
            cp == null || materialGlyph(context, sf) == null || !paint.hasGlyph(String(Character.toChars(cp)))
        }
        assertEquals("", missing.joinToString("\n"))
        names().forEach { (sf, _) -> assertTrue(sf, ink(drawSystemIconBitmap(context, sf, 48, Color.BLACK)!!) > 20) }
    }

    /** Given `star` and `star.fill`, when drawn, then the filled instance has more ink (SF `.fill` = Material FILL=1); an unknown name keeps the emoji fallback. */
    @Test
    fun fillVariantAndUnknownFallback() {
        assertTrue(ink(drawSystemIconBitmap(context, "star.fill", 48, Color.BLACK)!!) >
            ink(drawSystemIconBitmap(context, "star", 48, Color.BLACK)!!) * 5 / 4)
        assertFalse(isFilledSymbol("hourglass.bottomhalf.filled"))
        assertNull(materialGlyph(context, "no.such.symbol"))
        assertTrue(ink(drawSystemIconBitmap(context, "no.such.symbol", 24, Color.BLACK)!!) > 0)
    }
}
