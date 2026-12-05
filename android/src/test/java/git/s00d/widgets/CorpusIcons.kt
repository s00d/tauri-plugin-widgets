package git.s00d.widgets

import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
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
