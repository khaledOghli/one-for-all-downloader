package dev.oneforall.app

import org.junit.Assert.*
import org.junit.Test

class TransportStreamTest {
    private fun packet(pid: Int, start: Boolean, body: ByteArray): ByteArray {
        val p = ByteArray(188) { -1 }
        p[0] = 0x47; p[1] = ((if (start) 0x40 else 0) or (pid shr 8)).toByte(); p[2] = pid.toByte()
        val pad = 184 - body.size
        p[3] = if (pad > 0) 0x30 else 0x10
        if (pad > 0) { p[4] = (pad - 1).toByte(); if (pad > 1) p[5] = 0 }
        body.copyInto(p, 188 - body.size)
        return p
    }
    private fun bytes(vararg b: Int) = ByteArray(b.size) { b[it].toByte() }
    private val pat = bytes(0, 0, 0xB0, 13, 0, 1, 0xC1, 0, 0, 0, 1, 0xE1, 0, 0, 0, 0, 0)
    private val pmt = bytes(0, 2, 0xB0, 23, 0, 1, 0xC1, 0, 0, 0xE0, 0x50, 0xF0, 0, 0x1B, 0xE0, 0x50, 0xF0, 0, 0x0F, 0xE0, 0x51, 0xF0, 0, 0, 0, 0, 0)
    private fun pes(pts: Long, body: ByteArray): ByteArray = bytes(
        0, 0, 1, 0xE0, 0, 0, 0x80, 0x80, 5, (0x21 or (pts shr 29).toInt()) and 0xFF, (pts shr 22).toInt() and 0xFF, (pts shr 14).toInt() and 0xFE or 1, (pts shr 7).toInt() and 0xFF, (pts shl 1).toInt() and 0xFE or 1,
    ) + body
    private fun adts(size: Int) = bytes(0xFF, 0xF1, 0x50, 0x80, (size + 7) shr 3, ((size + 7) and 7 shl 5) or 0x1F, 0xFC) + ByteArray(size) { 9 }

    @Test fun `pictures are cut where they begin and sound one piece at a time`() {
        val video = mutableListOf<Triple<ByteArray, Long, Boolean>>()
        val audio = mutableListOf<Pair<ByteArray, Long>>()
        val d = TransportStream.Demuxer({ b, t, k -> video += Triple(b, t, k) }, { b, t -> audio += b to t })
        val all = listOf(
            packet(0, true, pat), packet(0x100, true, pmt),
            packet(0x50, true, pes(9000, bytes(0, 0, 0, 1, 0x65, 1, 2))),
            packet(0x51, true, pes(9000, adts(20) + adts(30))),
            // The rest of the first picture stands at the beginning of the next block.
            packet(0x50, true, pes(12000, bytes(3, 4, 0, 0, 1, 0x41, 5))),
        )
        all.forEach { d.feed(it, 0) }
        d.end()
        assertEquals(2, video.size)
        assertArrayEquals(bytes(0, 0, 0, 1, 0x65, 1, 2, 3, 4), video[0].first)
        assertArrayEquals(bytes(0, 0, 0, 1, 0x41, 5), video[1].first)
        assertEquals(listOf(9000L to true, 12000L to false), video.map { it.second to it.third })
        assertEquals(listOf(20, 30), audio.map { it.first.size })
        assertEquals(listOf(9000L, 9000L + 1024 * 90_000 / 44100), audio.map { it.second })
    }

    @Test fun `noise breaks nothing`() {
        val r = java.util.Random(1)
        val d = TransportStream.Demuxer({ _, _, _ -> }, { _, _ -> })
        d.feed(packet(0, true, pat), 0); d.feed(packet(0x100, true, pmt), 0)
        repeat(20_000) {
            val p = ByteArray(188).also(r::nextBytes)
            p[0] = 0x47
            if (it % 3 == 0) { p[1] = 0x40; p[2] = 0x50 } else if (it % 3 == 1) { p[1] = 0x40; p[2] = 0x51 }
            runCatching { d.feed(p, 0) }.onFailure { e -> throw AssertionError("packet $it", e) }
        }
        d.end()
    }
}
