package dev.oneforall.app

import android.content.Context
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import com.yausername.youtubedl_android.YoutubeDL
import com.yausername.youtubedl_android.YoutubeDLRequest
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

/** [exact]: the site told the size; otherwise it is worked out from the bitrate. */
data class Quality(val height: Int, val fps: Int, val size: Long?, val codec: String, val exact: Boolean = true)
data class Entry(val url: String, val title: String, val duration: Double?, val thumb: String?, val saved: Boolean)

/** What a link holds, before anything is saved. */
data class Look(
    val title: String, val list: Boolean, val thumb: String?, val duration: Double?, val uploader: String,
    val qualities: List<Quality> = emptyList(), val audio: Long? = null, val saved: Boolean = false, val entries: List<Entry> = emptyList(),
    /** Set when the link is a file rather than a page or a video. */
    val file: Remote? = null,
)

object Lookup {
    /** Asks the site once. Takes some seconds, so never on the main thread. */
    fun look(c: Context, url: String, list: Boolean, id: String): Look {
        // A zip, a game or an app is fetched as it is, no video reader needed.
        if (!list) Files.probe(url)?.let { return Look(it.name, false, null, null, "", file = it) }
        Engine.prepare(c)
        val r = YoutubeDLRequest(url)
        if (list) { r.addOption("--flat-playlist"); r.addOption("--yes-playlist"); r.addOption("--playlist-end", "500") } else r.addOption("--no-playlist")
        r.addOption("-J")
        r.addOption("--socket-timeout", "30")
        val o = JSONObject(YoutubeDL.getInstance().execute(r, id).out)
        val saved = File(c.filesDir, "saved.txt").takeIf { it.exists() }?.readLines()?.toHashSet().orEmpty()
        fun mark(e: JSONObject) = "${e.optString("ie_key", e.optString("extractor_key")).lowercase()} ${e.optString("id")}" in saved
        val entries = o.optJSONArray("entries")
        if (list || entries != null) {
            val found = (0 until (entries?.length() ?: 0)).mapNotNull { entries!!.optJSONObject(it) }.mapNotNull { e ->
                val link = listOf(e.optString("webpage_url"), e.optString("url")).firstOrNull { it.startsWith("http") } ?: return@mapNotNull null
                Entry(link, e.optString("title"), e.optDouble("duration").takeIf { !it.isNaN() }, picture(e), mark(e))
            }
            return Look(o.optString("title"), true, null, null, uploader(o), entries = found)
        }
        val (heights, audio) = qualities(o, !Engine.ffmpegRuns)
        return Look(o.optString("title"), false, picture(o), o.optDouble("duration").takeIf { !it.isNaN() }, uploader(o), heights, audio, mark(o))
    }

    fun stop(id: String) = runCatching { YoutubeDL.getInstance().destroyProcessById(id) }

    private fun uploader(o: JSONObject) = o.optString("uploader").ifBlank { o.optString("channel") }

    /** The smallest picture that is still sharp. */
    private fun picture(o: JSONObject): String? {
        val all = o.optJSONArray("thumbnails")
        val pics = (0 until (all?.length() ?: 0)).mapNotNull { all!!.optJSONObject(it) }.filter { it.optString("url").startsWith("https://") }
        val sharp = pics.filter { it.optInt("width") >= 320 }
        return (sharp.minByOrNull { it.optInt("width") } ?: pics.lastOrNull())?.optString("url") ?: o.optString("thumbnail").takeIf { it.startsWith("https://") }
    }

    /**
     * Each height this phone can save, with the size it comes to. The download asks for
     * "res:H, then H.264", so this chooses the same way: at a height, H.264 first, then
     * frames a second, then bitrate. Without ffmpeg only H.264 with AAC can be joined.
     */
    fun qualities(o: JSONObject, plain: Boolean): Pair<List<Quality>, Long?> {
        val seconds = o.optDouble("duration").takeIf { !it.isNaN() } ?: 0.0
        val list = o.optJSONArray("formats") ?: return emptyList<Quality>() to null
        val all = (0 until list.length()).mapNotNull { list.optJSONObject(it) }
        fun v(f: JSONObject) = f.optString("vcodec", "")
        fun a(f: JSONObject) = f.optString("acodec", "none").ifBlank { "none" }
        fun bytes(f: JSONObject): Long? = f.optLong("filesize").takeIf { it > 0 } ?: f.optLong("filesize_approx").takeIf { it > 0 }
            ?: f.optDouble("tbr").takeIf { !it.isNaN() && it > 0 && seconds > 0 }?.let { (it * 125 * seconds).toLong() }
        val sounds = all.filter { v(it) == "none" && a(it) != "none" }
        val aac = sounds.filter { a(it).startsWith("mp4a") || it.optString("ext") == "m4a" }
        // Stereo first: surround is twice the size on a phone.
        val sound = (if (plain) aac else aac.ifEmpty { sounds }).maxWithOrNull(compareBy<JSONObject>({ it.optInt("audio_channels", 2) <= 2 }, { it.optDouble("abr").takeIf { d -> !d.isNaN() } ?: it.optDouble("tbr").takeIf { d -> !d.isNaN() } ?: 0.0 }))
        fun plays(f: JSONObject) = !plain || v(f).startsWith("avc1") || (v(f).isBlank() && f.optString("ext") == "mp4")
        fun short(f: JSONObject) = minOf(f.optInt("height"), f.optInt("width").takeIf { it > 0 } ?: f.optInt("height"))
        val videos = all.filter { v(it) != "none" && it.optInt("height") > 0 && plays(it) }
        val out = videos.map(::short).distinct().sortedDescending().map { h ->
            // Plain downloads before streaming playlists, as the engine ranks them.
            val f = videos.filter { short(it) == h }.maxWith(compareBy<JSONObject>({ !it.optString("protocol").startsWith("m3u8") }, { it.optInt("preference", 0) }, { v(it).startsWith("avc1") }, { it.optDouble("fps").takeIf { d -> !d.isNaN() } ?: 0.0 }, { it.optDouble("tbr").takeIf { d -> !d.isNaN() } ?: 0.0 }))
            val picture = bytes(f)
            val together = a(f) != "none"
            val size = if (together) picture else picture?.let { p -> sound?.let(::bytes)?.let { p + it } }
            val exact = f.optLong("filesize") > 0 && (together || (sound?.optLong("filesize") ?: 0) > 0)
            val c = v(f)
            Quality(h, f.optDouble("fps").takeIf { !it.isNaN() }?.toInt() ?: 0, size, if (c.startsWith("av01")) "AV1" else if (c.startsWith("vp9") || c.startsWith("vp09")) "VP9" else if (c.startsWith("hvc1") || c.startsWith("hev1")) "H.265" else "H.264", exact)
        }
        return out to sound?.let(::bytes)
    }
}

private val pictures = LruCache<String, ImageBitmap>(80)

/** A picture from the site. Kept in memory while the app runs. */
@Composable
fun Remote(url: String?, modifier: Modifier = Modifier) {
    var image by remember(url) { mutableStateOf(url?.let { pictures.get(it) }) }
    LaunchedEffect(url) {
        if (url == null || image != null) return@LaunchedEffect
        image = withContext(Dispatchers.IO) {
            runCatching {
                val c = URL(url).openConnection() as HttpURLConnection
                c.connectTimeout = 10_000
                c.readTimeout = 15_000
                c.inputStream.use { BitmapFactory.decodeStream(it) }?.asImageBitmap()
            }.getOrNull()
        }?.also { pictures.put(url, it) }
    }
    Box(modifier.background(MaterialTheme.colorScheme.secondaryContainer)) {
        image?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
    }
}

fun bytes(c: Context, n: Long): String = android.text.format.Formatter.formatShortFileSize(c, n)
fun length(seconds: Double): String {
    val s = seconds.toLong()
    return if (s >= 3600) "%d:%02d:%02d".format(s / 3600, s / 60 % 60, s % 60) else "%d:%02d".format(s / 60, s % 60)
}
