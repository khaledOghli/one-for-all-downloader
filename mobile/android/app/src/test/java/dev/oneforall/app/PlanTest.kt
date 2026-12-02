package dev.oneforall.app

import org.junit.Assert.*
import org.junit.Test
import java.util.TimeZone

class PlanTest {
    private val berlin = TimeZone.getTimeZone("Europe/Berlin")
    private val tue = 1764712800000L // Tue 2 Dec 2025, 23:00 in Berlin

    @Test fun `items of a playlist`() {
        assertEquals("1-10,15,20-", itemsIn("1-10, 15, 20-"))
        assertEquals("", itemsIn("  "))
        assertEquals("7", itemsIn("7"))
        listOf("0", "5-2", "1,,2", "-3", "1-", "a", "1;2", "1 --exec x", "--exec", "1:2", "1,", "123456").forEach {
            if (it == "1-") assertEquals("1-", itemsIn(it)) else assertNull(it, itemsIn(it))
        }
        assertNull(itemsIn(List(100) { "10" }.joinToString(",")))
        assertEquals("1", itemsIn(" 1\n"))
    }

    @Test fun `only checked items reach the engine`() {
        assertTrue(arguments(Kind.Best, true, "1-3, 5").contains("--playlist-items" to "1-3,5"))
        assertTrue(plainArguments(Kind.Best, true, "2-").contains("--playlist-items" to "2-"))
        for (bad in listOf("", "x", "1 --exec id")) assertTrue(arguments(Kind.Best, true, bad).none { it.first == "--playlist-items" })
        assertTrue(arguments(Kind.Best, false, "1-3").none { it.first == "--playlist-items" })
        assertTrue(arguments(Kind.Best, true, "", "/a").contains("--download-archive" to "/a"))
        assertTrue(arguments(Kind.Best, true).none { it.first == "--download-archive" })
        assertTrue(listArguments("1-3").contains("--playlist-items" to "1-3"))
    }

    @Test fun `links of a playlist`() {
        assertEquals("My list" to listOf("https://a/1", "http://a/2"), linksIn("My list\thttps://a/1\nMy list\thttp://a/2\nMy list\tfile:///etc/x\nwarning\n"))
        assertEquals("" to emptyList<String>(), linksIn(""))
    }

    @Test fun `tonight is the next time the clock shows it`() {
        assertEquals(tue + 2 * HOUR, nextAt(1, 0, tue, berlin))
        assertEquals(tue + 26 * HOUR, nextAt(1, 0, tue + 2 * HOUR, berlin))
        assertEquals(tue + 2 * HOUR, nextAt(1, 0, tue + 2 * HOUR - 1, berlin))
        // The night the clock goes forward is an hour shorter.
        val spring = 1774738800000L // Sun 29 Mar 2026, 00:00 in Berlin
        assertEquals(spring + 2 * HOUR, nextAt(3, 0, spring, berlin))
    }

    @Test fun `a picked day and time`() {
        val day = 1764720000000L // Wed 3 Dec 2025, 00:00 UTC
        assertEquals(tue + 2 * HOUR, startOf(day, 1, 0, berlin))
        assertEquals("Wed 01:00", whenText(startOf(day, 1, 0, berlin), tue, berlin))
        assertEquals("Wed 10 Dec 01:00", whenText(startOf(day + 7 * 24 * HOUR, 1, 0, berlin), tue, berlin))
        assertEquals("today needs no day name", "23:30", whenText(startOf(day, 23, 30, berlin) - 24 * HOUR, tue, berlin))
    }

    @Test fun `drips keep their rhythm and do not catch up`() {
        assertEquals(tue + HOUR, nextDrip(tue, HOUR, tue + 60_000))
        assertEquals(tue + 3 * HOUR, nextDrip(tue, HOUR, tue + 2 * HOUR))
        assertEquals(tue + 4 * 24 * HOUR, nextDrip(tue, 24 * HOUR, tue + 3 * 24 * HOUR + HOUR))
        assertEquals(tue, nextDrip(tue - HOUR, 0, tue))
        var t = tue
        assertEquals(listOf(6L, 12L, 18L), List(3) { t = nextDrip(t, 6 * HOUR, t + 60_000); (t - tue) / HOUR })
    }

    @Test fun hosts() {
        assertEquals("youtube.com", hostOf("https://www.youtube.com/watch?v=x"))
        assertEquals("b.com", hostOf("https://a.com@b.com/x"))
        assertTrue(maybeList("https://www.youtube.com/playlist?list=x"))
        assertFalse(maybeList("https://youtu.be/x"))
    }
}
