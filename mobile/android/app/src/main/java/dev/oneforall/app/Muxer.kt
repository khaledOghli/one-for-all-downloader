package dev.oneforall.app

import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.media.MediaMuxer
import java.io.File
import java.nio.ByteBuffer

/** Joins picture and sound with Android's own media engine, for phones on which
 * ffmpeg cannot run. Nothing is encoded again. */
object Muxer {
    private class Track(val source: MediaExtractor, val format: MediaFormat, var out: Int = -1)

    private fun tracksIn(file: File): Int {
        val x = MediaExtractor()
        return try { x.setDataSource(file.path); x.trackCount } finally { x.release() }
    }

    fun mux(given: List<File>, out: File, kinds: List<String> = listOf("video/", "audio/")) {
        val made = mutableListOf<File>()
        try {
            join(given.map { f ->
                val whole = File(out.path + ".${made.size}.part")
                if (TransportStream.looksLikeOne(f)) { made += whole; if (TransportStream.remux(f, whole)) whole else f } else f
            }, out, kinds)
        } finally {
            made.forEach { it.delete() }
        }
    }

    private fun join(inputs: List<File>, out: File, kinds: List<String>) {
        val open = mutableListOf<MediaExtractor>()
        try {
            val tracks = kinds.mapNotNull { kind ->
                inputs.firstNotNullOfOrNull { file ->
                    val x = MediaExtractor().also { open += it }
                    runCatching { x.setDataSource(file.path) }.getOrNull() ?: return@firstNotNullOfOrNull null
                    val i = (0 until x.trackCount).firstOrNull { x.getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.startsWith(kind) == true } ?: return@firstNotNullOfOrNull null
                    x.selectTrack(i)
                    Track(x, x.getTrackFormat(i))
                }
            }
            check(tracks.isNotEmpty()) { "ERROR: The file holds nothing this phone can play" }
            val muxer = MediaMuxer(out.path, MediaMuxer.OutputFormat.MUXER_OUTPUT_MPEG_4)
            tracks.firstOrNull { it.format.containsKey(MediaFormat.KEY_ROTATION) }?.let { muxer.setOrientationHint(it.format.getInteger(MediaFormat.KEY_ROTATION)) }
            tracks.forEach { it.out = muxer.addTrack(it.format) }
            muxer.start()
            val size = tracks.maxOf { if (it.format.containsKey(MediaFormat.KEY_MAX_INPUT_SIZE)) it.format.getInteger(MediaFormat.KEY_MAX_INPUT_SIZE) else 0 }.coerceIn(1 shl 20, 16 shl 20)
            val buffer = ByteBuffer.allocateDirect(size)
            val info = MediaCodec.BufferInfo()
            // Sound often starts a little before zero, which the writer refuses: that part is
            // left out. A picture is moved along instead, as the rest of it builds on the first.
            val shift = maxOf(0L, -(tracks.first().source.sampleTime))
                .takeIf { tracks.first().format.getString(MediaFormat.KEY_MIME)?.startsWith("video/") == true } ?: 0L
            // Whichever is behind goes next, so players can read both as they go.
            while (true) {
                val t = tracks.filter { it.source.sampleTrackIndex >= 0 }.minByOrNull { it.source.sampleTime } ?: break
                val n = t.source.readSampleData(buffer, 0)
                if (n < 0) break
                val key = t.source.sampleFlags and MediaExtractor.SAMPLE_FLAG_SYNC != 0
                val time = t.source.sampleTime + shift
                info.set(0, n, time, if (key) MediaCodec.BUFFER_FLAG_KEY_FRAME else 0)
                if (time >= 0) muxer.writeSampleData(t.out, buffer, info)
                t.source.advance()
            }
            muxer.stop()
            muxer.release()
            check(tracks.size == tracksIn(out)) { "ERROR: Picture and sound could not be joined on this phone" }
        } finally {
            open.forEach { it.release() }
        }
    }
}
