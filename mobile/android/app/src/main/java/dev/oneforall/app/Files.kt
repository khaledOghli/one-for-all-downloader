package dev.oneforall.app

import java.io.File
import java.io.IOException
import java.io.RandomAccessFile
import java.net.HttpURLConnection
import java.net.URL
import java.net.URLDecoder
import kotlin.concurrent.thread

/** A link that is a file (zip, rar, game, installer...) rather than a page or a video. */
data class Remote(val url: String, val name: String, val size: Long?, val mime: String, val ranges: Boolean, val validator: String) {
    val https get() = url.startsWith("https://")
}

/**
 * Downloads any file the way a download manager does: up to six connections at once, and
 * when one is done early it takes over half of the biggest piece still to come, so the last
 * minute is as fast as the first. What arrived is written down, so a pause, a lost
 * connection or a closed app goes on from there, unless the file changed on the site.
 */
object Files {
    /** Said as it is: sites that guard against bots refuse a browser name that does not fit the connection. */
    private val AGENT = "OneForAll (Android ${android.os.Build.VERSION.RELEASE})"
    private const val CONNECTIONS = 6
    private const val PIECE = 4L shl 20
    private val pages = setOf("text/html", "application/xhtml+xml", "application/json", "text/xml", "application/xml")
    private val streams = setOf("application/vnd.apple.mpegurl", "application/x-mpegurl", "audio/mpegurl", "application/dash+xml")
    /** Ends that say "file", whatever the site answers about its type. */
    private val endings = Safety.PROGRAMS + setOf("zip", "rar", "7z", "tar", "gz", "tgz", "xz", "bz2", "zst", "cab", "pdf", "epub", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "csv", "txt", "torrent", "obb", "pak")

    /** Only encrypted links: this phone does not send downloads in the clear. */
    fun secure(url: String): String = if (url.startsWith("http://", ignoreCase = true)) "https://" + url.substring(7) else url

    private fun open(url: String, method: String = "GET", range: String? = null, ifRange: String = ""): HttpURLConnection {
        val c = URL(url).openConnection() as HttpURLConnection
        c.requestMethod = method
        c.connectTimeout = 15_000
        c.readTimeout = 30_000
        c.instanceFollowRedirects = true
        c.setRequestProperty("User-Agent", AGENT)
        c.setRequestProperty("Accept-Encoding", "identity")
        range?.let { c.setRequestProperty("Range", it) }
        if (ifRange.isNotBlank() && range != null) c.setRequestProperty("If-Range", ifRange)
        return c
    }

    /** Whether the link is a file, and what the site says about it. Null for pages and videos. */
    fun probe(link: String, sure: Boolean = false): Remote? {
        if (!link.startsWith("http://", true) && !link.startsWith("https://", true)) return null
        val url = secure(link)
        val ending = Safety.ext(URL(url).path).takeIf { it in endings }
        // Looking: a link that cannot be reached is left to the video reader. Downloading: it is a lost connection.
        val c = runCatching { open(url, range = "bytes=0-0").also { it.connect(); it.responseCode } }
            .getOrElse { if (sure) throw IOException("ERROR: The connection was lost (${it.javaClass.simpleName})") else return null }
        try {
            val code = c.responseCode
            if (code !in 200..299) return if (ending != null) error("ERROR: The site answered $code for this file") else null
            val type = c.contentType.orEmpty().substringBefore(';').trim().lowercase()
            if (ending == null && (type in pages || type in streams || type.startsWith("video/") || type.startsWith("audio/") || type.isBlank())) return null
            if (type in pages && Safety.ext(URL(url).path) !in setOf("html", "htm", "xml", "json")) return null
            val total = c.getHeaderField("Content-Range")?.substringAfterLast('/')?.toLongOrNull() ?: c.contentLengthLong.takeIf { it > 0 && code == 200 }
            val final = c.url.toString()
            return Remote(final, nameOf(c.getHeaderField("Content-Disposition"), final, type), total, type, code == 206, c.getHeaderField("ETag") ?: c.getHeaderField("Last-Modified") ?: "")
        } finally { c.disconnect() }
    }

    /** The site's name for it, made safe to be a file name here. */
    fun nameOf(disposition: String?, url: String, type: String): String {
        val d = disposition.orEmpty()
        val star = Regex("""filename\*\s*=\s*[^']*'[^']*'([^;]+)""", RegexOption.IGNORE_CASE).find(d)?.groupValues?.get(1)?.let { runCatching { URLDecoder.decode(it.trim(), "UTF-8") }.getOrNull() }
        val plain = Regex("""filename\s*=\s*"?([^";]+)"?""", RegexOption.IGNORE_CASE).find(d)?.groupValues?.get(1)?.trim()
        val fromUrl = runCatching { URLDecoder.decode(URL(url).path.substringAfterLast('/'), "UTF-8") }.getOrNull()
        var name = clean(star ?: plain ?: fromUrl ?: "").ifBlank { "download" }
        if (!name.contains('.')) android.webkit.MimeTypeMap.getSingleton().getExtensionFromMimeType(type)?.let { name += ".$it" }
        return name
    }

    /** No folders, no hidden files, nothing a file system refuses. Invisible characters stay,
     * so the safety check can see them. */
    fun clean(name: String): String = name.substringAfterLast('/').substringAfterLast('\\')
        .filter { it >= ' ' && it !in "<>:\"|?*" }.trim().trimStart('.').take(150).trim()

    private class Piece(var start: Long, var end: Long, var done: Long = 0) {
        val left get() = end - start + 1 - done
    }

    /** Downloads [r] into [dir] and returns the finished file. [halted] is asked often. */
    fun download(r: Remote, dir: File, halted: () -> Boolean, step: (done: Long, total: Long?, speed: Long) -> Unit): File {
        dir.mkdirs()
        val target = File(dir, r.name)
        if (r.size != null && target.length() == r.size) return target
        val part = File(dir, "file.part")
        val state = File(dir, ".file")
        var pieces = resume(state, r, part)
        if (pieces == null) {
            part.delete()
            pieces = if (r.ranges && r.size != null && r.size >= PIECE) split(r.size) else listOf(Piece(0, (r.size ?: Long.MAX_VALUE / 2) - 1))
        }
        if (r.size != null) RandomAccessFile(part, "rw").use { if (it.length() != r.size) it.setLength(r.size) }
        val all = pieces.toMutableList()
        val lock = Any()
        val failed = java.util.concurrent.atomic.AtomicReference<Throwable?>(null)
        fun save() = synchronized(lock) { write(state, r, all) }

        // Takes half of the biggest piece still to come, so a free connection keeps working.
        fun steal(): Piece? = synchronized(lock) {
            if (!r.ranges || r.size == null) return@synchronized null
            val big = all.filter { it.left > 2 * (1 shl 20) }.maxByOrNull { it.left } ?: return@synchronized null
            val from = big.start + big.done + big.left / 2
            Piece(from, big.end).also { big.end = from - 1; all += it }
        }

        fun run(first: Piece) {
            var p: Piece? = first
            while (p != null && failed.get() == null && !halted()) {
                var tries = 0
                while (p.left > 0 && failed.get() == null && !halted()) {
                    try {
                        fetch(r, part, p, lock, halted)
                    } catch (e: IOException) {
                        if (halted()) return
                        // A changed file cannot be stitched together from two versions.
                        if (e.message == CHANGED) { failed.compareAndSet(null, e); return }
                        if (++tries > (if (e is Busy) 8 else 5)) { failed.compareAndSet(null, e); return }
                        Thread.sleep(if (e is Busy) (e.after ?: (5L * tries)) * 1000 else 1000L shl (tries - 1))
                    }
                }
                p = steal()
            }
        }

        val workers = all.filter { it.left > 0 }.take(CONNECTIONS).map { p -> thread(name = "file-${p.start}") { run(p) } }.toMutableList()
        // Pieces that were split before a pause, beyond the first six, are taken in turn.
        val waiting = all.filter { it.left > 0 }.drop(CONNECTIONS).toMutableList()
        var last = System.nanoTime(); var before = done(all, lock)
        var speed = 0L
        while (true) {
            workers.removeAll { !it.isAlive }
            if (workers.size < CONNECTIONS && waiting.isNotEmpty() && failed.get() == null && !halted()) waiting.removeAt(0).let { p -> workers += thread { run(p) } }
            if (workers.isEmpty()) break
            Thread.sleep(400)
            val now = System.nanoTime(); val have = done(all, lock)
            val instant = (have - before) * 1_000_000_000L / maxOf(now - last, 1)
            speed = if (speed == 0L) instant else (speed * 7 + instant * 3) / 10
            last = now; before = have
            step(have, r.size, speed)
            save()
        }
        save()
        failed.get()?.let { if (it.message == CHANGED) { state.delete(); part.delete() }; throw it }
        if (halted()) throw IOException("halted")
        val have = done(all, lock)
        if (r.size != null) check(have == r.size && part.length() == r.size) { "ERROR: The file arrived incomplete. Try again; it goes on from what arrived." }
        else RandomAccessFile(part, "rw").use { it.setLength(have) }
        check(part.renameTo(target)) { "ERROR: The file could not be finished on this phone" }
        state.delete()
        return target
    }

    private const val CHANGED = "ERROR: The file changed on the site while it was downloading, so it starts again."

    private fun done(all: List<Piece>, lock: Any) = synchronized(lock) { all.sumOf { it.done } }

    private fun split(size: Long): List<Piece> {
        val n = minOf(CONNECTIONS.toLong(), size / PIECE).coerceAtLeast(1)
        val each = size / n
        return (0 until n).map { i -> Piece(i * each, if (i == n - 1) size - 1 else (i + 1) * each - 1) }
    }

    /** Reads one piece from where it stands; the piece's end may shrink while it runs. */
    private fun fetch(r: Remote, part: File, p: Piece, lock: Any, halted: () -> Boolean) {
        val from = synchronized(lock) { p.start + p.done }
        val known = r.size != null
        val c = open(r.url, range = if (known && r.ranges) "bytes=$from-${p.end}" else if (from > 0 && r.ranges) "bytes=$from-" else null, ifRange = r.validator)
        try {
            val code = c.responseCode
            if (code == 416) return
            // Too many requests, or down for a moment: wait as long as the site asks (within reason).
            if (code == 429 || code == 503) throw Busy(code, c.getHeaderField("Retry-After")?.trim()?.toLongOrNull()?.coerceIn(1, 120))
            if (code !in 200..299) throw IOException(if (code == 404 || code == 410) "ERROR: HTTP Error $code: it is no longer there" else if (code == 403) "ERROR: The site refused it (403). The link may have expired." else "ERROR: HTTP Error $code")
            // Asked for a part and got the whole file: it changed, or the site forgot it can.
            if (from > 0 && code == 200) throw IOException(CHANGED)
            RandomAccessFile(part, "rw").use { out ->
                out.seek(from)
                c.inputStream.use { input ->
                    val buf = ByteArray(1 shl 16)
                    var pos = from
                    while (!halted()) {
                        val room = synchronized(lock) { p.end - pos + 1 }
                        if (room <= 0) break
                        val n = input.read(buf, 0, minOf(buf.size.toLong(), room).toInt())
                        if (n < 0) { if (known) throw IOException("ERROR: The connection was lost") else { synchronized(lock) { p.end = pos - 1 }; break } }
                        out.write(buf, 0, n)
                        pos += n
                        synchronized(lock) { p.done += n }
                    }
                }
            }
        } finally { c.disconnect() }
    }

    /** "url size validator" then one "start end done" line per piece. */
    private fun write(state: File, r: Remote, all: List<Piece>) {
        val tmp = File(state.path + ".tmp")
        tmp.writeText(buildString {
            append(r.url).append('\n').append(r.size ?: -1).append('\n').append(r.validator.replace('\n', ' ')).append('\n')
            all.forEach { append("${it.start} ${it.end} ${it.done}\n") }
        })
        tmp.renameTo(state)
    }

    private fun resume(state: File, r: Remote, part: File): List<Piece>? {
        if (!state.exists() || !part.exists()) return null
        val lines = state.readLines()
        if (lines.size < 4 || lines[1].toLongOrNull() != (r.size ?: -1) || lines[2] != r.validator.replace('\n', ' ')) return null
        // Without a size or a way to ask for a part, only a fresh start is certain.
        if (r.size == null || !r.ranges) return null
        return lines.drop(3).mapNotNull { l -> l.split(' ').mapNotNull { it.toLongOrNull() }.takeIf { it.size == 3 }?.let { Piece(it[0], it[1], it[2]) } }.takeIf { it.isNotEmpty() }
    }

    /** Bytes kept for going on. */
    fun kept(dir: File): Long {
        val state = File(dir, ".file").takeIf { it.exists() } ?: return 0
        return state.readLines().drop(3).sumOf { l -> l.split(' ').getOrNull(2)?.toLongOrNull() ?: 0 }
    }
}

/** The site asks to slow down (429) or is down for a moment (503): worth waiting for, not a failure. */
class Busy(code: Int, val after: Long?) : java.io.IOException("ERROR: The site is busy (HTTP Error $code)")
