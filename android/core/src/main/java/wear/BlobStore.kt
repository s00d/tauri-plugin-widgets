package git.s00d.widgets.wear

import java.io.File

/**
 * The watch's blob cache (ADR 0014 §7): `dir/<sha>`, content addressed. Only `WatchMirror`'s
 * executor writes; renderers read files by sha (written to a temp file and renamed, so a
 * reader never sees half a file). Past [budget] bytes the least recently used go first.
 */
class BlobStore(private val dir: File, private val budget: Long) {
    private val shaName = Regex("[0-9a-f]{64}")

    fun has(sha: String): Boolean = shaName.matches(sha) && File(dir, sha).isFile

    /** The file of [sha] (marked used), or null. */
    fun file(sha: String): File? {
        if (!has(sha)) return null
        val f = File(dir, sha)
        f.setLastModified(System.currentTimeMillis())
        return f
    }

    /** Store [bytes] under [sha]; false (nothing stored) when they do not hash to it. */
    fun put(sha: String, bytes: ByteArray): Boolean {
        if (!shaName.matches(sha) || Blobs.sha256(bytes) != sha) return false
        dir.mkdirs()
        val tmp = File(dir, "$sha.tmp")
        tmp.writeBytes(bytes)
        return tmp.renameTo(File(dir, sha))
    }

    /** Drop every blob not in [referenced], then the least recently used referenced ones past the budget. */
    fun gc(referenced: Set<String>) {
        val files = dir.listFiles()?.filter { it.isFile }.orEmpty()
        files.filter { it.name !in referenced }.forEach { it.delete() }
        var kept = files.filter { it.name in referenced }.sortedByDescending { it.lastModified() }
        var total = kept.sumOf { it.length() }
        while (total > budget && kept.isNotEmpty()) {
            val oldest = kept.last()
            total -= oldest.length()
            oldest.delete()
            kept = kept.dropLast(1)
        }
    }

    fun shas(): Set<String> = dir.listFiles()?.map { it.name }?.filter { shaName.matches(it) }?.toSet().orEmpty()

    fun bytes(): Long = dir.listFiles()?.filter { it.isFile }?.sumOf { it.length() } ?: 0L

    fun clear() {
        dir.listFiles()?.forEach { it.delete() }
    }
}
