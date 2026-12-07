package git.s00d.widgets.wear

import java.io.File

/**
 * The watch's blob cache (ADR 0014 §7): `dir/<sha>`, content addressed. Only `WatchMirror`'s
 * executor writes; renderers read files by sha (written to a temp file and renamed, so a
 * reader never sees half a file). A referenced blob is never evicted (it would be fetched
 * again by every context); [budget] bounds only the unreferenced ones kept beside them, least
 * recently used first out. Apple's `TauriWatchBlobs` keeps the same rule.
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

    /**
     * Keep every blob in [referenced]; of the others, the most recently used while the whole
     * cache fits [budget], the rest deleted (temp files too). Returns the bytes the referenced
     * blobs alone are over the budget (0 when they fit): reported, never evicted.
     */
    fun gc(referenced: Set<String>): Long {
        val files = dir.listFiles()?.filter { it.isFile }.orEmpty()
        files.filter { !shaName.matches(it.name) }.forEach { it.delete() }
        val blobs = files.filter { shaName.matches(it.name) }
        var total = blobs.filter { it.name in referenced }.sumOf { it.length() }
        val overflow = (total - budget).coerceAtLeast(0L)
        for (f in blobs.filter { it.name !in referenced }.sortedByDescending { it.lastModified() }) {
            if (total + f.length() <= budget) total += f.length() else f.delete()
        }
        return overflow
    }

    fun shas(): Set<String> = dir.listFiles()?.map { it.name }?.filter { shaName.matches(it) }?.toSet().orEmpty()

    fun bytes(): Long = dir.listFiles()?.filter { it.isFile }?.sumOf { it.length() } ?: 0L

    fun clear() {
        dir.listFiles()?.forEach { it.delete() }
    }
}
