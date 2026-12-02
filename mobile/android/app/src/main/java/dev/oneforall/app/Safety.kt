package dev.oneforall.app

import java.io.File
import java.io.RandomAccessFile
import java.security.MessageDigest

/** Whether a downloaded file is what it says, and how careful to be with it. The rules are
 * in docs/SAFETY.md; the desktop and the iPhone follow the same ones. */
enum class Level { Safe, Careful, Danger }

data class Safety(val level: Level = Level.Safe, val reasons: List<String> = emptyList(), val kind: String = "", val sha256: String = "") {
    fun add(l: Level, why: String): Safety {
        val all = (reasons + why).distinct().sortedByDescending { r -> DANGER_WORDS.any { it in r } }
        return copy(level = maxOf(level, l), reasons = all)
    }

    fun note(why: String) = if (why in reasons) this else copy(reasons = reasons + why)

    /** The first line people read. */
    val summary: String get() {
        val head = when (level) { Level.Safe -> "Looks safe"; Level.Careful -> "Be careful"; Level.Danger -> "Dangerous" }
        return if (level != Level.Safe && reasons.isNotEmpty()) "$head: ${reasons.first()}" else head
    }

    companion object {
        private val DANGER_WORDS = listOf("pretends", "really a", "invisible", "outside its folder", "zip bomb", "virus")
        val PROGRAMS = setOf(
            "exe", "msi", "msix", "msixbundle", "appx", "appxbundle", "bat", "cmd", "com", "scr", "pif", "cpl", "vbs", "vbe", "js", "jse",
            "wsf", "wsh", "hta", "ps1", "psm1", "reg", "lnk", "jar", "dll", "sys", "dmg", "pkg", "mpkg", "app", "command", "sh", "run",
            "apk", "xapk", "apks", "aab", "ipa", "deb", "rpm", "appimage", "iso", "img", "vhd", "vhdx",
        )
        private val MACROS = setOf("docm", "xlsm", "pptm", "dotm", "xltm")
        private val ARCHIVES = setOf("zip", "rar", "7z", "tar", "gz", "tgz", "xz", "bz2", "zst", "cab")
        private val HARMLESS = setOf(
            "pdf", "doc", "docx", "xls", "xlsx", "ppt", "pptx", "txt", "rtf", "csv", "odt", "jpg", "jpeg", "png", "gif", "bmp", "webp",
            "heic", "svg", "mp4", "mov", "mkv", "avi", "webm", "mp3", "m4a", "wav", "flac", "ogg", "zip", "rar", "7z", "html", "htm",
        )
        private val PROGRAM_KINDS = setOf("Windows program", "Linux program", "Mac program")
        private const val ZIP_BOMB = 1L shl 30

        fun ext(name: String) = name.substringAfterLast('.', "").trim().lowercase()

        private val KINDS = listOf(
            "PDF document" to setOf("pdf"),
            "Archive" to setOf("zip", "rar", "7z", "tar", "gz", "tgz", "xz", "bz2", "zst"),
            "Program" to setOf("exe", "msi", "dmg", "pkg", "apk", "aab", "ipa", "deb", "rpm", "appimage", "jar"),
            "Disk image" to setOf("iso", "img"),
            "Document" to setOf("doc", "docx", "odt", "rtf", "pages"),
            "Spreadsheet" to setOf("xls", "xlsx", "ods", "csv", "numbers"),
            "Presentation" to setOf("ppt", "pptx", "odp", "key"),
            "Book" to setOf("epub", "mobi", "azw3"),
            "Picture" to setOf("jpg", "jpeg", "png", "gif", "webp", "heic", "avif", "svg", "bmp", "tif", "tiff"),
            "Video" to setOf("mp4", "mov", "mkv", "webm", "avi", "m4v"),
            "Sound" to setOf("mp3", "m4a", "aac", "flac", "wav", "ogg", "opus"),
            "Text" to setOf("txt", "md", "json", "xml", "log"),
            "Font" to setOf("ttf", "otf", "woff", "woff2"),
        )

        /** What kind of file this is, in words people use: "report.pdf" is a "PDF document". */
        fun kind(name: String): String = ext(name).let { e -> KINDS.firstOrNull { e in it.second }?.first ?: "File" }
        private fun hides(c: Char) = c in '‪'..'‮' || c in '⁦'..'⁩' || c == '‎' || c == '‏'

        /** "invoice.pdf.exe": the harmless-looking part and the real one. */
        private fun double(name: String): Pair<String, String>? {
            val parts = name.lowercase().split('.')
            if (parts.size < 3) return null
            val last = parts.last().trim()
            val before = parts[parts.size - 2].trim()
            return if (last in PROGRAMS && before in HARMLESS) before to last else null
        }

        /** Rules 1 to 5: what the name and the way it came tell, before anything is saved. */
        fun byName(name: String, https: Boolean): Safety {
            var s = Safety()
            val e = ext(name)
            if (name.any(::hides)) s = s.add(Level.Danger, "The name hides its real type with invisible characters.")
            val d = double(name)
            s = when {
                d != null -> s.add(Level.Danger, "It pretends to be a .${d.first} but is a .${d.second} program.")
                e in PROGRAMS -> s.add(Level.Careful, "It is a program or installer. Only open it if you trust where it came from.")
                e in MACROS -> s.add(Level.Careful, "This kind of Office file can hold macros. Only allow them if you trust where it came from.")
                else -> s
            }
            if (!https && (e in PROGRAMS || e in ARCHIVES)) s = s.add(Level.Careful, "It came without encryption (http), so it could have been changed on the way.")
            return s
        }

        /** What the first bytes say the file really is. */
        fun sniff(h: ByteArray): String? {
            fun at(i: Int, vararg sig: Int) = h.size >= i + sig.size && sig.indices.all { h[i + it].toInt() and 0xFF == sig[it] }
            fun at(i: Int, sig: String) = at(i, *sig.map { it.code }.toIntArray())
            fun be32(i: Int) = if (h.size >= i + 4) ((h[i].toLong() and 0xFF) shl 24) or ((h[i + 1].toLong() and 0xFF) shl 16) or ((h[i + 2].toLong() and 0xFF) shl 8) or (h[i + 3].toLong() and 0xFF) else -1
            return when {
                at(0, "MZ") -> "Windows program"
                at(0, 0x7F, 'E'.code, 'L'.code, 'F'.code) -> "Linux program"
                at(0, 0xFE, 0xED, 0xFA, 0xCE) || at(0, 0xFE, 0xED, 0xFA, 0xCF) || at(0, 0xCE, 0xFA, 0xED, 0xFE) || at(0, 0xCF, 0xFA, 0xED, 0xFE) -> "Mac program"
                // The same start is a Java class, whose next number is its version (45 and up).
                at(0, 0xCA, 0xFE, 0xBA, 0xBE) && be32(4) in 0..39 -> "Mac program"
                at(0, "#!") -> "Script"
                at(0, "PK\u0003\u0004") || at(0, "PK\u0005\u0006") -> "ZIP"
                at(0, 'R'.code, 'a'.code, 'r'.code, '!'.code, 0x1A, 0x07) -> "RAR"
                at(0, '7'.code, 'z'.code, 0xBC, 0xAF, 0x27, 0x1C) -> "7Z"
                at(0, 0x1F, 0x8B) -> "GZIP"
                at(0, 0xFD, '7'.code, 'z'.code, 'X'.code, 'Z'.code, 0) -> "XZ"
                at(0, "BZh") -> "BZIP2"
                at(0, "%PDF") -> "PDF"
                at(0, 0x89, 'P'.code, 'N'.code, 'G'.code) -> "PNG"
                at(0, 0xFF, 0xD8, 0xFF) -> "JPEG"
                at(0, "GIF8") -> "GIF"
                at(0, "RIFF") && at(8, "WEBP") -> "WEBP"
                at(0, "RIFF") && at(8, "WAVE") -> "WAV"
                at(0, "RIFF") && at(8, "AVI ") -> "AVI"
                at(4, "ftyp") -> "MP4"
                at(0, 0x1A, 0x45, 0xDF, 0xA3) -> "MKV"
                at(0, "ID3") || (h.size > 1 && h[0].toInt() and 0xFF == 0xFF && h[1].toInt() and 0xE0 == 0xE0) -> "MP3"
                at(0, "OggS") -> "OGG"
                at(0, "fLaC") -> "FLAC"
                at(0, 0xD0, 0xCF, 0x11, 0xE0) -> "Office or Windows installer"
                at(0, "xar!") -> "Mac installer"
                page(h) -> "Web page"
                else -> null
            }
        }

        private fun page(h: ByteArray): Boolean {
            val t = String(h, 0, minOf(h.size, 512), Charsets.ISO_8859_1).trimStart('﻿', ' ', '\n', '\r', '\t').lowercase()
            return t.startsWith("<!doctype html") || t.startsWith("<html") || (t.startsWith("<") && "<head" in t)
        }

        /** Rules 6 to 9 and 11: looks inside the file that arrived. A web page where a file
         * was expected is an error, not a file. */
        fun inspect(file: File, name: String, https: Boolean): Safety {
            var s = byName(name, https)
            val len = file.length()
            check(len > 0) { "ERROR: The site sent an empty file" }
            val e = ext(name)
            RandomAccessFile(file, "r").use { f ->
                val head = ByteArray(minOf(512L, len).toInt()).also { f.readFully(it) }
                var kind = sniff(head)
                if (kind == null && len > 0x8006) {
                    val cd = ByteArray(5); f.seek(0x8001); f.readFully(cd)
                    if (String(cd, Charsets.ISO_8859_1) == "CD001") kind = "Disc image"
                }
                check(kind != "Web page" || e in setOf("html", "htm", "xhtml", "xml", "svg")) { "ERROR: The site sent a web page instead of the file. It may need signing in, or the link has expired." }
                if (kind != null) {
                    s = s.copy(kind = kind)
                    if (kind in PROGRAM_KINDS && e !in PROGRAMS) {
                        // A name that says nothing (.bin, .dat) hides nothing: the contents decide.
                        s = if (e.isEmpty() || e in setOf("bin", "dat", "data")) s.add(Level.Careful, "It is a ${kind.lowercase()}. Only open it if you trust where it came from.")
                        else s.add(Level.Danger, "It is named .$e but is really a ${kind.lowercase()}.")
                    }
                    if (kind == "Script" && e !in PROGRAMS) s = s.add(Level.Careful, "It is a script that can run commands. Only run it if you trust where it came from.")
                    when (kind) {
                        "ZIP" -> s = zip(f, len, s)
                        "RAR", "7Z" -> s = s.note("What is inside a $kind file is not looked at here.")
                    }
                }
            }
            if (e in PROGRAMS && e !in setOf("apk", "xapk", "apks", "aab")) s = s.note("Programs for computers cannot run on this phone.")
            if (e in setOf("apk", "xapk", "apks")) s = s.note("Android checks apps with Play Protect when you install them.")
            return s.copy(sha256 = sha256(file))
        }

        fun sha256(file: File): String {
            val d = MessageDigest.getInstance("SHA-256")
            file.inputStream().use { i -> val b = ByteArray(1 shl 16); while (true) { val n = i.read(b); if (n < 0) break; d.update(b, 0, n) } }
            return d.digest().joinToString("") { "%02x".format(it) }
        }

        private fun u16(b: ByteArray, i: Int) = if (i + 2 <= b.size) (b[i].toLong() and 0xFF) or ((b[i + 1].toLong() and 0xFF) shl 8) else 0L
        private fun u32(b: ByteArray, i: Int) = if (i + 4 <= b.size) u16(b, i) or (u16(b, i + 2) shl 16) else 0L
        private fun u64(b: ByteArray, i: Int) = if (i + 8 <= b.size) u32(b, i) or (u32(b, i + 4) shl 32) else 0L

        /** Reads a zip's list of files without unpacking anything (rule 8). */
        private fun zip(f: RandomAccessFile, len: Long, start: Safety): Safety {
            var s = start
            val unreadable = "Its list of files could not be read, so what is inside was not checked."
            val tailLen = minOf(len, 65_557L).toInt()
            val tail = ByteArray(tailLen); f.seek(len - tailLen); f.readFully(tail)
            var pos = -1
            for (i in tailLen - 4 downTo 0) if (tail[i] == 'P'.code.toByte() && tail[i + 1] == 'K'.code.toByte() && tail[i + 2].toInt() == 5 && tail[i + 3].toInt() == 6) { pos = i; break }
            if (pos < 0) return s.add(Level.Careful, unreadable)
            var count = u16(tail, pos + 10); var size = u32(tail, pos + 12); var offset = u32(tail, pos + 16)
            // Over 65535 files or 4 GB, the real numbers are in a second, larger record.
            if ((count == 0xFFFFL || size == 0xFFFFFFFFL || offset == 0xFFFFFFFFL) && pos >= 20 && u32(tail, pos - 20) == 0x07064B50L) {
                val z = ByteArray(56); val at = u64(tail, pos - 12)
                if (at in 0..(len - 56)) { f.seek(at); f.readFully(z); if (u32(z, 0) == 0x06064B50L) { count = u64(z, 32); size = u64(z, 40); offset = u64(z, 48) } }
            }
            if (size > (64L shl 20) || offset < 0 || offset + size > len) return s.add(Level.Careful, unreadable)
            val cd = ByteArray(size.toInt()); f.seek(offset); f.readFully(cd)
            var i = 0; var seen = 0L; var unpacked = 0L; var locked = false
            val programs = mutableListOf<String>()
            while (seen < count && i + 46 <= cd.size && u32(cd, i) == 0x02014B50L) {
                val flags = u16(cd, i + 8)
                var full = u32(cd, i + 24)
                val n = u16(cd, i + 28).toInt(); val x = u16(cd, i + 30).toInt(); val c = u16(cd, i + 32).toInt()
                if (i + 46 + n > cd.size) break
                val name = String(cd, i + 46, n, Charsets.UTF_8)
                // Sizes over 4 GB sit in an extra field.
                var j = i + 46 + n
                while (j + 4 <= minOf(i + 46 + n + x, cd.size)) {
                    val id = u16(cd, j); val l = u16(cd, j + 2).toInt()
                    if (id == 1L && full == 0xFFFFFFFFL) full = u64(cd, j + 4)
                    j += 4 + l
                }
                unpacked += full
                locked = locked || flags and 1L == 1L
                val clean = name.replace('\\', '/')
                if (clean.startsWith("/") || clean.split('/').any { it == ".." } || (clean.length > 1 && clean[1] == ':')) s = s.add(Level.Danger, "It tries to put a file outside its folder ($name).")
                val file = clean.substringAfterLast('/')
                if (file.any(::hides)) s = s.add(Level.Danger, "A file inside hides its real type with invisible characters.")
                val d = double(file)
                if (d != null) s = s.add(Level.Danger, "A file inside pretends to be a .${d.first} but is a .${d.second} program ($file).")
                else if (ext(file) in PROGRAMS && !clean.endsWith("/")) programs += file
                i += 46 + n + x + c
                seen++
            }
            if (unpacked > ZIP_BOMB && unpacked / maxOf(len, 1) > 100) s = s.add(Level.Danger, "It unpacks to ${unpacked shr 30} GB from only ${len shr 20} MB: a zip bomb, made to fill the disk.")
            if (locked) s = s.add(Level.Careful, "It is locked with a password, so what is inside cannot be checked.")
            if (programs.isNotEmpty()) {
                val more = if (programs.size > 3) " and ${programs.size - 3} more" else ""
                s = s.add(Level.Careful, "It holds programs (${programs.take(3).joinToString(", ")}$more). Only run them if you trust where it came from.")
            }
            return s
        }
    }
}
