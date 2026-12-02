package dev.oneforall.app

import org.json.JSONObject

/** What a file on the phone can be turned into. */
enum class Recipe(val label: String, val note: String, val ext: String, val sound: Boolean = false) {
    P720("720p", "smaller MP4", "mp4"),
    P480("480p", "smallest MP4", "mp4"),
    Fit("Under 16 MB", "for chats", "mp4"),
    Mute("No sound", "picture only", "mp4"),
    Fast("Double speed", "twice as fast", "mp4"),
    Gif("GIF", "first 5 seconds", "gif"),
    M4a("M4A", "plays everywhere", "m4a", true),
    Mp3("MP3", "music", "mp3", true),
}

/** What is inside a file, as far as converting needs to know. */
data class Media(val seconds: Double = 0.0, val video: String? = null, val audio: String? = null)

/** With ffmpeg everything, without it what needs no encoding, and MP3, for which LAME is in the app. */
fun recipes(m: Media, ffmpeg: Boolean): List<Recipe> = Recipe.entries.filter {
    when {
        ffmpeg && m.video == null -> m.audio != null && (it.sound || it == Recipe.Fast)
        ffmpeg -> !it.sound || m.audio != null
        it == Recipe.Mp3 -> m.audio != null
        it == Recipe.M4a -> m.audio == "audio/mp4a-latm"
        it == Recipe.Mute -> m.audio != null && m.video in listOf("video/avc", "video/hevc", "video/mp4v-es", "video/3gpp")
        else -> false
    }
}

/** An answer of ffprobe. Covers of songs look like a video and are not one. */
fun mediaOf(json: String): Media {
    val o = JSONObject(json)
    val streams = o.optJSONArray("streams") ?: return Media()
    var m = Media(o.optJSONObject("format")?.optString("duration")?.toDoubleOrNull() ?: 0.0)
    for (i in 0 until streams.length()) {
        val s = streams.getJSONObject(i)
        val name = s.optString("codec_name")
        when (s.optString("codec_type")) {
            "video" -> if (m.video == null && s.optJSONObject("disposition")?.optInt("attached_pic") != 1) m = m.copy(video = name)
            "audio" -> if (m.audio == null) m = m.copy(audio = name)
        }
    }
    return m
}

/** Only real media is opened, so a file cannot make the converter read other files. */
private val ONLY = listOf(
    "-protocol_whitelist", "file,pipe", "-format_whitelist",
    "aac,ac3,aiff,amr,asf,avi,caf,eac3,flac,flv,gif,matroska,webm,mov,mp4,m4a,3gp,3g2,mj2,mp3,mpeg,mpegts,ogg,wav,wv",
)

fun probeArguments(input: String) = listOf("-v", "error") + ONLY + listOf("-show_format", "-show_streams", "-of", "json", "-i", input)

const val FIT_BYTES = 16_000_000L

/** Picture and sound in bits per second that stay under the limit, and how tall the picture may be. */
fun fit(seconds: Double, factor: Double = 1.0): Triple<Int, Int, Int>? {
    if (seconds <= 0) return null
    val all = FIT_BYTES * 8 * 0.93 * factor / seconds
    val sound = if (all > 400_000) 96_000 else if (all > 150_000) 64_000 else 32_000
    val picture = (all - sound).coerceAtMost(4_000_000.0).toInt()
    if (picture < 60_000) return null
    return Triple(picture, sound, when { picture > 1_500_000 -> 720; picture > 600_000 -> 480; picture > 250_000 -> 360; else -> 240 })
}

/** Scales the short side, never up, and keeps the sides even, which H.264 asks for. */
private fun short(side: Int) = "scale=w='if(gte(iw,ih),-2,trunc(min($side,iw)/2)*2)':h='if(gte(iw,ih),trunc(min($side,ih)/2)*2,-2)',setsar=1"

private const val EVEN = "scale=w='trunc(iw/2)*2':h='trunc(ih/2)*2'"

/** The arguments of ffmpeg for one conversion. */
fun convertArguments(r: Recipe, m: Media, input: String, output: String, factor: Double = 1.0): List<String> = buildList {
    addAll(listOf("-y", "-nostdin", "-hide_banner", "-loglevel", "error", "-nostats", "-progress", "pipe:1"))
    addAll(ONLY)
    if (r == Recipe.Gif) addAll(listOf("-t", "5"))
    addAll(listOf("-i", input, "-sn", "-dn", "-map_metadata", "0"))
    val sharp = listOf("-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p")
    if (m.video != null && !r.sound) addAll(listOf("-map", "0:V:0"))
    if (m.audio != null && r != Recipe.Mute && r != Recipe.Gif) addAll(listOf("-map", "0:a:0"))
    when (r) {
        Recipe.P720, Recipe.P480 -> { add("-vf"); add(short(if (r == Recipe.P720) 720 else 480)); addAll(sharp); addAll(listOf("-crf", "23", "-c:a", "aac", "-b:a", "128k", "-ac", "2")) }
        Recipe.Fit -> {
            val (picture, sound, side) = requireNotNull(fit(m.seconds, factor)) { "ERROR: It is too long to fit into 16 MB" }
            add("-vf"); add(short(side)); addAll(sharp)
            addAll(listOf("-b:v", "$picture", "-maxrate", "$picture", "-bufsize", "${picture * 2}", "-c:a", "aac", "-b:a", "$sound", "-ac", if (sound < 64_000) "1" else "2"))
        }
        Recipe.Mute -> if (m.video in listOf("h264", "hevc")) { addAll(listOf("-c:v", "copy")); if (m.video == "hevc") addAll(listOf("-tag:v", "hvc1")) } else { add("-vf"); add(EVEN); addAll(sharp) }
        Recipe.Fast -> {
            if (m.video != null) { add("-vf"); add("setpts=PTS/2,$EVEN"); addAll(sharp); addAll(listOf("-crf", "21", "-fpsmax", "60")) }
            if (m.audio != null) addAll(listOf("-af", "atempo=2", "-c:a", "aac", "-b:a", "160k"))
        }
        Recipe.Gif -> { add("-vf"); add("fps=12,scale=w='min(480,iw)':h=-2,split[a][b];[a]palettegen[p];[b][p]paletteuse"); addAll(listOf("-loop", "0")) }
        Recipe.M4a -> addAll(if (m.audio == "aac") listOf("-c:a", "copy") else listOf("-c:a", "aac", "-b:a", "192k"))
        Recipe.Mp3 -> addAll(listOf("-c:a", "libmp3lame", "-q:a", "2", "-id3v2_version", "3"))
    }
    if (r.ext == "mp4" || r.ext == "m4a") addAll(listOf("-movflags", "+faststart"))
    add(output)
}

/** Double speed of a song is a song. */
fun extensionOf(r: Recipe, m: Media) = if (r == Recipe.Fast && m.video == null) "m4a" else r.ext

/** A name that came from another app, made safe to save under. */
fun safeName(raw: String?): String =
    raw.orEmpty().replace(Regex("""[\u0000-\u001f/\\:*?"<>|]"""), " ").trim().trimStart('.').let { if ('.' in it) it.substringBeforeLast('.') else it }.trim().take(80).ifBlank { "video" }
