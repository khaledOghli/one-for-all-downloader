package dev.oneforall.app

import org.junit.Assert.*
import org.junit.Test

class RecipeTest {
    private val film = Media(60.0, "h264", "aac")
    private fun args(r: Recipe, m: Media = film) = convertArguments(r, m, "/in put", "/out put")
    private fun List<String>.after(key: String) = this[indexOf(key) + 1]

    @Test fun `every recipe names its file once and opens only media`() {
        for (r in Recipe.entries) {
            val a = args(r)
            assertEquals("/in put", a.after("-i"))
            assertEquals("/out put", a.last())
            assertTrue(a.indexOf("-format_whitelist") < a.indexOf("-i"))
            assertEquals("file,pipe", a.after("-protocol_whitelist"))
            assertFalse("concat" in a.after("-format_whitelist") || "hls" in a.after("-format_whitelist"))
        }
    }

    @Test fun `what each one does`() {
        assertTrue("720" in args(Recipe.P720).after("-vf") && args(Recipe.P720).after("-c:v") == "libx264")
        assertEquals("yuv420p", args(Recipe.P480).after("-pix_fmt"))
        assertFalse(args(Recipe.Mute).contains("0:a:0"))
        assertEquals("copy", args(Recipe.Mute).after("-c:v"))
        assertEquals("libx264", args(Recipe.Mute, Media(60.0, "vp9", "opus")).after("-c:v"))
        assertEquals("copy", args(Recipe.M4a).after("-c:a"))
        assertEquals("aac", args(Recipe.M4a, Media(60.0, "vp9", "opus")).after("-c:a"))
        assertFalse(args(Recipe.Mp3).contains("0:V:0"))
        assertEquals("atempo=2", args(Recipe.Fast).after("-af"))
        assertFalse(args(Recipe.Fast, Media(60.0, null, "mp3")).contains("-vf"))
        assertFalse(args(Recipe.Fast, Media(60.0, "h264", null)).contains("-af"))
        assertEquals("5", args(Recipe.Gif).after("-t"))
    }

    @Test fun `under 16 MB fits`() {
        for (seconds in listOf(5.0, 60.0, 300.0, 900.0, 1200.0)) {
            val (picture, sound, _) = fit(seconds)!!
            assertTrue((picture + sound).toDouble() * seconds / 8 <= FIT_BYTES * 0.94)
        }
        assertNull(fit(4 * 3600.0))
        assertNull(fit(0.0))
        assertEquals(720, fit(30.0)!!.third)
        assertEquals(240, fit(900.0)!!.third)
        assertThrows(IllegalArgumentException::class.java) { args(Recipe.Fit, Media(4 * 3600.0, "h264", "aac")) }
    }

    @Test fun `only what works is offered`() {
        assertEquals(Recipe.entries.toList(), recipes(film, true))
        assertEquals(listOf(Recipe.Fast, Recipe.M4a, Recipe.Mp3), recipes(Media(1.0, null, "mp3"), true))
        assertEquals(listOf(Recipe.Mute, Recipe.M4a, Recipe.Mp3), recipes(Media(1.0, "video/avc", "audio/mp4a-latm"), false))
        assertEquals(listOf(Recipe.Mp3), recipes(Media(1.0, "video/x-vnd.on2.vp9", "audio/opus"), false))
        assertEquals(listOf(Recipe.M4a, Recipe.Mp3), recipes(Media(1.0, null, "audio/mp4a-latm"), false))
        assertFalse(Recipe.M4a in recipes(Media(1.0, "h264", null), true))
    }

    @Test fun `names from other apps are made safe`() {
        assertEquals("a b", safeName("a/b.mp4"))
        assertEquals("video", safeName("../"))
        assertEquals("video", safeName(null))
        assertEquals("Holiday 2025", safeName("Holiday 2025.mov"))
        assertEquals("m4a", extensionOf(Recipe.Fast, Media(1.0, null, "mp3")))
    }

    @Test fun `the header of an MP3`() {
        val h = Mp3.id3(Mp3.Tags("Über", "", ByteArray(200) { 7 }))
        assertEquals("ID3", String(h, 0, 3))
        val size = (h[6].toInt() shl 21) or (h[7].toInt() shl 14) or (h[8].toInt() shl 7) or h[9].toInt()
        assertEquals(h.size, 10 + size)
        assertEquals("TIT2", String(h, 10, 4))
        assertEquals(3 + 8, h[17].toInt())
        assertTrue("APIC" in String(h, Charsets.ISO_8859_1) && "TPE1" !in String(h, Charsets.ISO_8859_1))
        assertEquals(0, Mp3.id3(Mp3.Tags()).size)
    }
}
