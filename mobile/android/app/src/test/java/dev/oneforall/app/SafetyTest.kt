package dev.oneforall.app

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import java.io.ByteArrayOutputStream
import java.io.File

/** The rules of docs/SAFETY.md, the same cases as the desktop's tests. */
class SafetyTest {
    private fun file(name: String, bytes: ByteArray): Safety {
        val dir = File(System.getProperty("java.io.tmpdir"), "ofa-safety-${System.nanoTime()}").apply { mkdirs() }
        val f = File(dir, name).apply { writeBytes(bytes) }
        return try { Safety.inspect(f, name, true) } finally { dir.deleteRecursively() }
    }

    /** A zip in its plainest form, with chosen sizes and flags. */
    private fun zipOf(vararg entries: Triple<String, Long, Int>): ByteArray {
        val out = ByteArrayOutputStream(); val central = ByteArrayOutputStream()
        fun ByteArrayOutputStream.u16(v: Int) { write(v and 0xFF); write(v shr 8 and 0xFF) }
        fun ByteArrayOutputStream.u32(v: Long) { u16((v and 0xFFFF).toInt()); u16((v shr 16 and 0xFFFF).toInt()) }
        for ((name, full, flags) in entries) {
            val at = out.size().toLong(); val n = name.toByteArray()
            out.write("PK\u0003\u0004".toByteArray()); out.u16(20); out.u16(flags); out.write(ByteArray(10)); out.u32(1); out.u32(full); out.u16(n.size); out.u16(0); out.write(n); out.write('x'.code)
            central.write("PK\u0001\u0002".toByteArray()); central.u16(20); central.u16(20); central.u16(flags); central.write(ByteArray(10)); central.u32(1); central.u32(full); central.u16(n.size); central.write(ByteArray(12)); central.u32(at); central.write(n)
        }
        val offset = out.size().toLong(); val c = central.toByteArray()
        out.write(c); out.write("PK\u0005\u0006".toByteArray()); out.write(ByteArray(4)); out.u16(entries.size); out.u16(entries.size); out.u32(c.size.toLong()); out.u32(offset); out.u16(0)
        return out.toByteArray()
    }

    @Test fun names() {
        assertEquals(Level.Safe, Safety.byName("holiday.mp4", true).level)
        assertEquals(Level.Careful, Safety.byName("setup.exe", true).level)
        assertEquals(Level.Careful, Safety.byName("game.apk", true).level)
        assertEquals(Level.Careful, Safety.byName("report.xlsm", true).level)
        assertEquals(Level.Danger, Safety.byName("invoice.pdf.exe", true).level)
        assertEquals(Level.Danger, Safety.byName("song.MP3.scr", true).level)
        assertEquals(Level.Danger, Safety.byName("photo‮gpj.exe", true).level)
        assertEquals("version numbers are no disguise", Level.Careful, Safety.byName("tool.v2.1.exe", true).level)
        assertEquals(Level.Careful, Safety.byName("big.zip", false).level)
        assertEquals(Level.Safe, Safety.byName("film.mp4", false).level)
    }

    @Test fun content() {
        val disguised = file("photo.jpg", "MZ\u0090\u0000 a program".toByteArray(Charsets.ISO_8859_1))
        assertEquals(Level.Danger, disguised.level)
        assertTrue(disguised.reasons[0], "named .jpg but is really a windows program" in disguised.reasons[0])
        val exe = file("setup.exe", "MZ\u0090\u0000".toByteArray(Charsets.ISO_8859_1))
        assertEquals(Level.Careful to "Windows program", exe.level to exe.kind)
        assertEquals(64, exe.sha256.length)
        assertEquals(Level.Safe to "PNG", file("real.png", byteArrayOf(0x89.toByte(), 'P'.code.toByte(), 'N'.code.toByte(), 'G'.code.toByte(), 13, 10)).let { it.level to it.kind })
        assertEquals(Level.Careful, file("tool", byteArrayOf(0x7F, 'E'.code.toByte(), 'L'.code.toByte(), 'F'.code.toByte(), 2, 1)).level)
        val rar = file("game.rar", "Rar!\u001a\u0007\u0001\u0000".toByteArray(Charsets.ISO_8859_1))
        assertEquals(Level.Safe, rar.level)
        assertTrue("not looked at" in rar.reasons[0])
    }

    @Test fun `a bin file is judged by what is in it`() {
        assertEquals(Level.Safe, file("100MB.bin", ByteArray(64)).level)
        assertEquals(Level.Careful, file("tool.bin", byteArrayOf(0x7F, 'E'.code.toByte(), 'L'.code.toByte(), 'F'.code.toByte(), 2, 1)).level)
    }

    @Test fun `a page is no file`() {
        assertThrows(IllegalStateException::class.java) { file("game.zip", "\n  <!DOCTYPE html><html><head><title>Sign in</title>".toByteArray()) }
        assertThrows(IllegalStateException::class.java) { file("game.zip", ByteArray(0)) }
    }

    @Test fun zips() {
        assertEquals(Level.Safe to 0, file("photos.zip", zipOf(Triple("a.jpg", 10, 0), Triple("b/c.png", 10, 0))).let { it.level to it.reasons.size })
        val game = file("game.zip", zipOf(Triple("game/setup.exe", 10, 0), Triple("game/data.pak", 10, 0)))
        assertTrue(game.level == Level.Careful && "setup.exe" in game.reasons[0])
        val locked = file("locked.zip", zipOf(Triple("a.txt", 10, 1)))
        assertTrue(locked.level == Level.Careful && "password" in locked.reasons[0])
        val evil = file("evil.zip", zipOf(Triple("../../.bashrc", 10, 0)))
        assertTrue(evil.level == Level.Danger && "outside its folder" in evil.reasons[0])
        assertEquals(Level.Danger, file("docs.zip", zipOf(Triple("docs/invoice.pdf.exe", 10, 0))).level)
        val bomb = file("bomb.zip", zipOf(Triple("a", 0xFFFFFFFEL, 0), Triple("b", 0xFFFFFFFEL, 0)))
        assertTrue(bomb.reasons.toString(), bomb.level == Level.Danger && bomb.reasons.any { "zip bomb" in it })
        assertTrue("could not be read" in file("broken.zip", "PK\u0003\u0004 cut short".toByteArray()).reasons[0])
    }

    @Test fun `names from sites cannot climb out of the folder`() {
        assertEquals("passwd", Files.clean("../../etc/passwd"))
        assertEquals("evil.exe", Files.clean("..\\..\\evil.exe"))
        assertEquals("bashrc", Files.clean(".bashrc"))
        assertFalse(Files.clean("a\u0000b<c>.zip").any { it < ' ' || it in "<>" })
        assertTrue("invisible characters stay for the check", '‮' in Files.clean("photo‮gpj.exe"))
    }

    @Test fun `only encrypted links`() {
        assertEquals("https://example.com/a.zip", Files.secure("http://example.com/a.zip"))
        assertEquals("https://example.com/a.zip", Files.secure("https://example.com/a.zip"))
    }

    @Test fun `a file is named by its kind`() {
        assertEquals("PDF document", Safety.kind("Report.PDF"))
        assertEquals("Archive", Safety.kind("a.7z"))
        assertEquals("File", Safety.kind("big.bin"))
    }
}
