package dev.oneforall.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioFormat
import android.media.MediaCodec
import android.media.MediaExtractor
import android.media.MediaFormat
import android.os.Build
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.RandomAccessFile
import java.nio.ByteBuffer

/** LAME, built with this app, so it runs on every phone. */
object Lame {
    init { System.loadLibrary("mp3") }
    external fun open(rate: Int, channels: Int, kbps: Int): Long
    external fun encode(handle: Long, pcm: ByteBuffer, offset: Int, frames: Int, channels: Int, float: Boolean, out: ByteArray): Int
    external fun flush(handle: Long, out: ByteArray): Int
    external fun tag(handle: Long, out: ByteArray): Int
    external fun close(handle: Long)
}

/** Turns any sound Android can play into an MP3, a piece at a time. */
object Mp3 {
    class Tags(val title: String = "", val artist: String = "", val cover: ByteArray? = null)

    /** What stands before the sound: ID3v2.3, which every player reads. */
    fun id3(t: Tags): ByteArray {
        val body = ByteArrayOutputStream()
        fun frame(id: String, data: ByteArray) {
            body.write(id.toByteArray(Charsets.US_ASCII))
            body.write(ByteBuffer.allocate(4).putInt(data.size).array())
            body.write(byteArrayOf(0, 0))
            body.write(data)
        }
        fun words(text: String) = byteArrayOf(1, 0xFF.toByte(), 0xFE.toByte()) + text.toByteArray(Charsets.UTF_16LE)
        if (t.title.isNotBlank()) frame("TIT2", words(t.title))
        if (t.artist.isNotBlank()) frame("TPE1", words(t.artist))
        if (t.cover != null) frame("APIC", byteArrayOf(0) + "image/jpeg".toByteArray() + byteArrayOf(0, 3, 0) + t.cover)
        val n = body.size()
        if (n == 0) return ByteArray(0)
        return "ID3".toByteArray() + byteArrayOf(3, 0, 0, (n shr 21 and 127).toByte(), (n shr 14 and 127).toByte(), (n shr 7 and 127).toByte(), (n and 127).toByte()) + body.toByteArray()
    }

    /** A picture small enough to be carried along, as the JPEG players expect. */
    fun cover(data: ByteArray): ByteArray? = runCatching {
        val o = BitmapFactory.Options().apply { inJustDecodeBounds = true }
        BitmapFactory.decodeByteArray(data, 0, data.size, o)
        val side = maxOf(o.outWidth, o.outHeight)
        if (side <= 0) return null
        o.inJustDecodeBounds = false
        o.inSampleSize = Integer.highestOneBit(maxOf(1, side / 600))
        val b = BitmapFactory.decodeByteArray(data, 0, data.size, o) ?: return null
        val scale = 600f / maxOf(b.width, b.height)
        val small = if (scale < 1) Bitmap.createScaledBitmap(b, maxOf(1, (b.width * scale).toInt()), maxOf(1, (b.height * scale).toInt()), true) else b
        ByteArrayOutputStream().also { small.compress(Bitmap.CompressFormat.JPEG, 88, it) }.toByteArray()
    }.getOrNull()

    fun encode(input: File, out: File, tags: Tags, kbps: Int = 0, go: () -> Unit, step: (Float) -> Unit) {
        val x = MediaExtractor()
        var codec: MediaCodec? = null
        var lame = 0L
        val file = RandomAccessFile(out, "rw")
        try {
            x.setDataSource(input.path)
            val track = (0 until x.trackCount).firstOrNull { x.getTrackFormat(it).getString(MediaFormat.KEY_MIME)?.startsWith("audio/") == true } ?: error("ERROR: This file has no sound")
            x.selectTrack(track)
            val format = x.getTrackFormat(track)
            val long = if (format.containsKey(MediaFormat.KEY_DURATION)) format.getLong(MediaFormat.KEY_DURATION) else 0L
            codec = MediaCodec.createDecoderByType(format.getString(MediaFormat.KEY_MIME)!!)
            codec.configure(format, null, null, 0)
            codec.start()
            val head = id3(tags)
            file.setLength(0)
            file.write(head)
            val info = MediaCodec.BufferInfo()
            var mp3 = ByteArray(1 shl 16)
            var rate = 0
            var channels = 0
            var float = false
            var fed = false
            var idle = 0
            fun shape(f: MediaFormat) {
                val r = f.getInteger(MediaFormat.KEY_SAMPLE_RATE)
                channels = f.getInteger(MediaFormat.KEY_CHANNEL_COUNT)
                float = Build.VERSION.SDK_INT >= 24 && f.containsKey(MediaFormat.KEY_PCM_ENCODING) && f.getInteger(MediaFormat.KEY_PCM_ENCODING) == AudioFormat.ENCODING_PCM_FLOAT
                if (lame == 0L) { lame = Lame.open(r, channels, kbps); check(lame != 0L) { "ERROR: This sound cannot become an MP3" } }
                // Songs do not change their speed half-way; what does would play wrongly.
                else check(r == rate) { "ERROR: This sound cannot become an MP3" }
                rate = r
            }
            while (true) {
                go()
                // As much in as fits, so the decoder never waits for more.
                while (!fed) {
                    val i = codec.dequeueInputBuffer(0)
                    if (i < 0) break
                    run {
                        val n = x.readSampleData(codec.getInputBuffer(i)!!, 0)
                        if (n < 0) { codec.queueInputBuffer(i, 0, 0, 0, MediaCodec.BUFFER_FLAG_END_OF_STREAM); fed = true }
                        else { codec.queueInputBuffer(i, 0, n, x.sampleTime, 0); x.advance() }
                    }
                }
                val o = codec.dequeueOutputBuffer(info, 10_000)
                if (o == MediaCodec.INFO_OUTPUT_FORMAT_CHANGED) { shape(codec.outputFormat); continue }
                if (o < 0) { check(++idle < 1000) { "ERROR: This sound cannot become an MP3" }; continue }
                idle = 0
                if (info.size > 0) {
                    if (lame == 0L) shape(codec.outputFormat)
                    val frames = info.size / (channels * if (float) 4 else 2)
                    val need = frames * 5 / 4 + 7200
                    if (mp3.size < need) mp3 = ByteArray(need)
                    if (frames > 0) {
                        val n = Lame.encode(lame, codec.getOutputBuffer(o)!!, info.offset, frames, channels, float, mp3)
                        check(n >= 0) { "ERROR: This sound cannot become an MP3" }
                        file.write(mp3, 0, n)
                    }
                    if (long > 0) step((info.presentationTimeUs * 100f / long).coerceIn(0f, 100f))
                }
                codec.releaseOutputBuffer(o, false)
                if (info.flags and MediaCodec.BUFFER_FLAG_END_OF_STREAM != 0) break
            }
            check(lame != 0L) { "ERROR: This file has no sound" }
            val rest = Lame.flush(lame, mp3)
            if (rest > 0) file.write(mp3, 0, rest)
            val tag = Lame.tag(lame, mp3)
            if (tag > 0) { file.seek(head.size.toLong()); file.write(mp3, 0, tag) }
        } finally {
            if (lame != 0L) Lame.close(lame)
            runCatching { codec?.stop() }
            codec?.release()
            x.release()
            file.close()
        }
    }
}
