package dev.oneforall.app

import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import java.io.File
import java.nio.ByteBuffer
import kotlin.math.abs

/** MPEG streams, which many sites send. Android reads their pictures, but hands out several
 * pieces of sound as one, which no MP4 can hold. So they are taken apart here. */
object TransportStream {
    /** Takes the stream apart, one packet of 188 bytes after the other. Pure, so it can be tested. */
    class Demuxer(val video: (data: ByteArray, pts: Long, key: Boolean) -> Unit, val audio: (data: ByteArray, pts: Long) -> Unit) {
        private class Block(val pts: Long, val dts: Long, var data: ByteArray = ByteArray(1 shl 15), var size: Int = 0) {
            fun add(from: ByteArray, at: Int, n: Int) {
                if (size + n > data.size) data = data.copyOf(maxOf(data.size * 2, size + n))
                System.arraycopy(from, at, data, size, n)
                size += n
            }
        }

        private var pmt = -1
        private var videoId = -1
        private var audioId = -1
        private val pending = HashMap<Int, Block>()
        private var held: Block? = null
        private var offset = 0L
        private var last: Long? = null

        fun feed(p: ByteArray, o: Int) {
            fun at(i: Int) = p[o + i].toInt() and 255
            if (at(0) != 0x47) return
            val start = at(1) and 0x40 != 0
            val pid = at(1) and 0x1F shl 8 or at(2)
            val control = at(3) shr 4 and 3
            if (control and 1 == 0) return
            val body = if (control == 3) 5 + at(4) else 4
            if (body >= 188) return
            when (pid) {
                0 -> if (start) tables(p, o + body, 188 - body, false)
                pmt -> if (start) tables(p, o + body, 188 - body, true)
                videoId, audioId -> if (start) begin(pid, p, o + body, 188 - body) else pending[pid]?.add(p, o + body, 188 - body)
            }
        }

        fun end() {
            flush(videoId)
            flush(audioId)
            held?.let(::picture)
            held = null
        }

        private fun tables(p: ByteArray, o: Int, n: Int, streams: Boolean) {
            fun at(i: Int) = p[o + i].toInt() and 255
            val s = 1 + at(0)
            if (n <= s + 12) return
            val end = minOf(n, s + 3 + (at(s + 1) and 15 shl 8 or at(s + 2)) - 4)
            if (!streams) {
                var i = s + 8
                while (i + 4 <= end) {
                    if (at(i) shl 8 or at(i + 1) != 0) { pmt = at(i + 2) and 31 shl 8 or at(i + 3); return }
                    i += 4
                }
            } else if (at(s) == 2) {
                var i = s + 12 + (at(s + 10) and 15 shl 8 or at(s + 11))
                while (i + 5 <= end) {
                    val pid = at(i + 1) and 31 shl 8 or at(i + 2)
                    if (at(i) == 0x1B && videoId < 0) videoId = pid
                    if (at(i) == 0x0F && audioId < 0) audioId = pid
                    i += 5 + (at(i + 3) and 15 shl 8 or at(i + 4))
                }
            }
        }

        private fun begin(pid: Int, p: ByteArray, o: Int, n: Int) {
            fun at(i: Int) = p[o + i].toInt() and 255
            if (n <= 9 || at(0) != 0 || at(1) != 0 || at(2) != 1) return
            val flags = at(7) shr 6
            val head = 9 + at(8)
            if (head > n) return
            // Without a time of its own it continues what came before.
            if (flags and 2 == 0 || n < 14) { pending[pid]?.add(p, o + head, n - head); return }
            flush(pid)
            fun time(i: Int) = (at(i) shr 1 and 7).toLong() shl 30 or (at(i + 1).toLong() shl 22) or ((at(i + 2) shr 1).toLong() shl 15) or (at(i + 3).toLong() shl 7) or (at(i + 4) shr 1).toLong()
            val pts = time(9)
            pending[pid] = Block(pts, if (flags == 3 && n >= 19) time(14) else pts).also { it.add(p, o + head, n - head) }
        }

        private fun flush(pid: Int) {
            val b = pending.remove(pid) ?: return
            if (b.size == 0) return
            // Streams stitched together start their clock again, and it wraps after a day.
            if (pid == videoId || videoId < 0) {
                last?.let { if (abs(b.dts - it) > 90_000 * 10) offset += it + 3_000 - b.dts }
                last = b.dts
            }
            if (pid == videoId) hold(Block(b.pts + offset, b.dts + offset, b.data, b.size)) else sound(b.data, b.size, b.pts + offset)
        }

        /** A block need not begin where a picture does: what stands before its first start
         * code is the end of the picture before it. */
        private fun hold(b: Block) {
            var zeros = 0
            held?.let { h -> while (h.size > 0 && h.data[h.size - 1] == 0.toByte()) { h.size--; zeros++ } }
            val d = if (zeros == 0) b.data.copyOf(b.size) else ByteArray(zeros) + b.data.copyOf(b.size)
            val first = (0 until d.size - 2).firstOrNull { d[it].toInt() == 0 && d[it + 1].toInt() == 0 && d[it + 2].toInt() == 1 } ?: d.size
            held?.add(d, 0, first)
            if (first >= d.size) return
            held?.let(::picture)
            held = Block(b.pts, b.dts).also { it.add(d, first, d.size - first) }
        }

        private fun picture(b: Block) {
            val d = b.data
            val starts = (0 until b.size - 3).filter { d[it].toInt() == 0 && d[it + 1].toInt() == 0 && d[it + 2].toInt() == 1 }
            val out = java.io.ByteArrayOutputStream(b.size + 64)
            var key = false
            var real = false
            starts.forEachIndexed { k, from ->
                var end = starts.getOrNull(k + 1) ?: b.size
                while (end > from + 4 && d[end - 1].toInt() == 0) end--
                val type = d[from + 3].toInt() and 31
                if (type == 5) key = true
                if (type in 1..5) real = true
                // Android's writer cuts wrongly where it meets the short start code.
                if (type != 9) { out.write(byteArrayOf(0, 0, 0, 1)); out.write(d, from + 3, end - from - 3) }
            }
            if (real) video(out.toByteArray(), b.pts, key)
        }

        private fun sound(d: ByteArray, size: Int, pts: Long) {
            fun at(i: Int) = d[i].toInt() and 255
            var i = 0
            var n = 0L
            while (i + 7 <= size && at(i) == 0xFF && at(i + 1) and 0xF6 == 0xF0) {
                val head = if (at(i + 1) and 1 == 1) 7 else 9
                val length = at(i + 3) and 3 shl 11 or (at(i + 4) shl 3) or (at(i + 5) shr 5)
                val rate = RATES.getOrNull(at(i + 2) shr 2 and 15) ?: break
                if (length <= head || i + length > size) break
                audio(d.copyOfRange(i + head, i + length), pts + n * 1024 * 90_000 / rate)
                n++
                i += length
            }
        }
    }

    private val RATES = listOf(96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350)

    fun looksLikeOne(f: File): Boolean = runCatching {
        f.inputStream().use { i -> val b = ByteArray(377); var n = 0; while (n < 377) { val k = i.read(b, n, 377 - n); if (k < 0) break; n += k }; n == 377 && b[0].toInt() == 0x47 && b[188].toInt() == 0x47 && b[376].toInt() == 0x47 }
    }.getOrDefault(false)

    private class Enough : Exception()

    private fun read(f: File, d: Demuxer) = f.inputStream().buffered(1 shl 18).use { i ->
        val p = ByteArray(188)
        while (true) {
            var n = 0
            while (n < 188) { val k = i.read(p, n, 188 - n); if (k < 0) break; n += k }
            if (n < 188) break
            d.feed(p, 0)
        }
        d.end()
    }

    /** Writes it as an MP4, unchanged. False when it holds something this does not read. */
    fun remux(input: File, out: File): Boolean {
        var picture: MediaFormat? = null
        var sound: MediaFormat? = null
        val x = MediaExtractor()
        try {
            x.setDataSource(input.path)
            for (i in 0 until x.trackCount) {
                val f = x.getTrackFormat(i)
                when (f.getString(MediaFormat.KEY_MIME)) {
                    "video/avc" -> if (picture == null) picture = f
                    "audio/mp4a-latm" -> if (sound == null) sound = f
                    else -> return false
                }
            }
        } catch (e: java.io.IOException) { return false } finally { x.release() }
        if (picture == null && sound == null) return false
        // Where it begins: at a whole picture, and at the first sound after that.
        var first = -1L
        var firstSound = -1L
        fun enough() { if ((picture == null || first >= 0) && (sound == null || firstSound >= 0)) throw Enough() }
        try {
            read(input, Demuxer({ _, pts, key -> if (key && first < 0) first = pts; enough() }, { _, pts -> if (firstSound < 0) firstSound = pts; enough() }))
        } catch (e: Enough) { }
        if (picture != null && first < 0) return false
        val zero = if (picture == null) firstSound else if (sound == null || firstSound < 0) first else minOf(first, firstSound)
        val muxer = MediaMuxer(out.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
        try {
            val v = picture?.let(muxer::addTrack)
            val a = sound?.let(muxer::addTrack)
            muxer.start()
            val info = MediaCodec.BufferInfo()
            var begun = picture == null
            fun write(track: Int, data: ByteArray, pts: Long, flag: Int) {
                val t = (pts - zero) * 100 / 9
                if (t < 0) return
                info.set(0, data.size, t, flag)
                muxer.writeSampleData(track, ByteBuffer.wrap(data), info)
            }
            read(input, Demuxer({ d, pts, key ->
                if (key) begun = true
                if (v != null && begun) write(v, d, pts, if (key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
            }, { d, pts -> if (a != null) write(a, d, pts, MediaCodec.BUFFER_FLAG_KEY_FRAME) }))
            muxer.stop()
        } finally {
            muxer.release()
        }
        return true
    }
}
