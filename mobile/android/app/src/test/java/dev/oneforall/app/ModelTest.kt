package dev.oneforall.app

import org.junit.Assert.*
import org.junit.Test

class ModelTest {
    @Test fun `finds the link in what apps share`() {
        assertEquals("https://youtu.be/abc?si=x", linkIn("Watch \"Cats\" on YouTube\nhttps://youtu.be/abc?si=x"))
        assertEquals("https://vm.tiktok.com/Z/", linkIn("Check this! https://vm.tiktok.com/Z/ #fyp"))
        assertEquals("https://a.com/x", linkIn("(https://a.com/x)."))
        assertNull(linkIn("no link here"))
        assertNull(linkIn(null))
    }

    @Test fun `the usual choice plays everywhere`() {
        val a = arguments(Kind.Best, false)
        assertTrue(a.any { it.first == "-S" && it.second!!.startsWith("vcodec:h264") })
        assertTrue(a.contains("--merge-output-format" to "mp4"))
        assertTrue(a.any { it.first == "--no-playlist" })
        assertTrue(arguments(Kind.Mp3, true).any { it.first == "--yes-playlist" })
    }

    @Test fun `a smaller size never turns into sound only`() {
        for (a in listOf(arguments(Kind.P480, false), arguments(Kind.Best, false, height = 360))) {
            assertEquals(CAPPED, a.first { it.first == "-f" }.second)
        }
    }

    @Test fun `without ffmpeg picture and sound come as a pair`() {
        val f = plainArguments(Kind.Best, false).first { it.first == "-f" }.second!!
        assertTrue(f.startsWith("bv[vcodec^=avc1]+ba[acodec^=mp4a]/b") && ',' !in f)
    }

    @Test fun `errors are explained`() {
        assertTrue("signing in" in explain("ERROR: [Instagram] x: login required"))
        assertTrue("encrypts" in explain("ERROR: [x] This video is DRM protected"))
        assertEquals("Unable to extract data", explain("ERROR: [x] 123: Unable to extract data; please report this issue on x. Confirm you are on the latest version"))
        assertEquals("It did not work. Try again.", explain(""))
    }

    @Test fun `going on asks for the stream that was being saved`() {
        val a = arguments(Kind.Best, false)
        val f = a.first { it.first == "-f" }.second
        assertEquals("137+140/$f", pinned(a, "137+140").first { it.first == "-f" }.second)
        assertEquals(a.size, pinned(a, "137+140").size)
        // Nothing written down, or something that is no stream: as asked.
        assertEquals(a, pinned(a, null))
        assertEquals(a, pinned(a, ""))
        assertEquals(a, pinned(a, "137 --exec rm"))
    }

    @Test fun `a busy site is waited for, not given up on`() {
        assertEquals(BUSY, explain("ERROR: The site is busy (HTTP Error 429)"))
        assertEquals(BUSY, explain("ERROR: [youtube] abc: HTTP Error 503: Service Unavailable"))
        assertEquals("It is no longer there.", explain("ERROR: HTTP Error 404: it is no longer there"))
    }

    @Test fun `a picked height becomes the nearest usual quality`() {
        assertEquals(Kind.Best, kindFor(0))
        assertEquals(Kind.P480, kindFor(360))
        assertEquals(Kind.P720, kindFor(720))
        assertEquals(Kind.Best, kindFor(1080))
        assertEquals(Kind.Max, kindFor(2160))
    }
}
