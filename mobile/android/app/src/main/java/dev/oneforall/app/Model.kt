package dev.oneforall.app

import org.json.JSONArray
import org.json.JSONObject
import java.util.UUID

/** What people pick when they share a video. */
enum class Kind(val label: String, val note: String, val audio: Boolean = false, val height: Int? = null, val choosable: Boolean = true) {
    Best("Best", "plays everywhere"),
    P720("720p", "smaller", height = 720),
    P480("480p", "smallest", height = 480),
    Max("4K", "largest"),
    Mp3("MP3", "music", audio = true),
    M4a("M4A", "music, original", audio = true),
    /** Any file from a link, kept exactly as it is. */
    File("File", "as it is", choosable = false),
}

/** Paused keeps what arrived; Canceled throws it away. */
enum class State { Waiting, Running, Done, Failed, Canceled, Paused }

data class Job(
    val id: String = UUID.randomUUID().toString(),
    val url: String,
    val kind: Kind,
    val list: Boolean = false,
    val title: String = "",
    val state: State = State.Waiting,
    val percent: Float = 0f,
    val line: String = "",
    val files: List<String> = emptyList(),
    val mime: String = "",
    val error: String = "",
    val created: Long = System.currentTimeMillis(),
    /** Not before this moment; 0 is at once. */
    val start: Long = 0,
    /** The lowest goes first. */
    val rank: Long = created,
    /** Of a playlist: which items, whether to leave out what was saved before, and the pause between two. */
    val items: String = "",
    val skip: Boolean = false,
    val every: Long = 0,
    /** Links of a playlist that comes one by one, of how many, and how many did not work. */
    val left: List<String> = emptyList(),
    val total: Int = 0,
    val lost: Int = 0,
    /** Set when a file on this phone is converted instead; then the link is the file's address. */
    val recipe: Recipe? = null,
    /** A height picked from what the video really has; 0 goes by the kind. */
    val height: Int = 0,
    /** The site's own picture, until the file is there. */
    val thumb: String = "",
    /** "MP4 · 1080p · 85 MB", once saved. */
    val detail: String = "",
    /** Tries after a lost connection, each a little later. */
    val tries: Int = 0,
    /** Bytes that arrived and are kept for going on, after a pause, a lost connection or a failure. */
    val kept: Long = 0,
    /** For a file from a link: whether it looks safe, and why. */
    val safety: Safety? = null,
    /** The person chose "Save anyway" for a file found dangerous. */
    val risky: Boolean = false,
) {
    val active get() = state == State.Waiting || state == State.Running
    val label get() = recipe?.label ?: kind.label

    fun toJson(): JSONObject = JSONObject().put("id", id).put("url", url).put("kind", kind.name).put("list", list).put("title", title).put("state", state.name)
        .put("files", JSONArray(files)).put("mime", mime).put("error", error).put("created", created)
        .put("start", start).put("rank", rank).put("items", items).put("skip", skip).put("every", every)
        .put("left", JSONArray(left)).put("total", total).put("lost", lost).put("recipe", recipe?.name.orEmpty())
        .put("height", height).put("thumb", thumb).put("detail", detail).put("tries", tries).put("kept", kept).put("percent", percent.toDouble()).put("risky", risky)
        .put("safety", safety?.let { JSONObject().put("level", it.level.name).put("reasons", JSONArray(it.reasons)).put("kind", it.kind).put("sha256", it.sha256) })

    companion object {
        fun of(o: JSONObject): Job? = runCatching {
            fun list(key: String) = o.optJSONArray(key)?.let { a -> List(a.length()) { a.getString(it) } }.orEmpty()
            val created = o.getLong("created")
            Job(
                o.getString("id"), o.getString("url"), Kind.valueOf(o.getString("kind")), o.optBoolean("list"), o.getString("title"),
                State.valueOf(o.getString("state")), files = list("files"), mime = o.optString("mime"),
                error = o.optString("error"), created = created, start = o.optLong("start"), rank = o.optLong("rank", created), items = o.optString("items"),
                skip = o.optBoolean("skip"), every = o.optLong("every"), left = list("left"), total = o.optInt("total"), lost = o.optInt("lost"),
                recipe = Recipe.entries.firstOrNull { it.name == o.optString("recipe") },
                height = o.optInt("height"), thumb = o.optString("thumb"), detail = o.optString("detail"), tries = o.optInt("tries"), kept = o.optLong("kept"), percent = o.optDouble("percent", 0.0).toFloat(), risky = o.optBoolean("risky"),
                safety = o.optJSONObject("safety")?.let { s -> Safety(Level.entries.firstOrNull { it.name == s.optString("level") } ?: Level.Safe, s.optJSONArray("reasons")?.let { a -> List(a.length()) { a.getString(it) } }.orEmpty(), s.optString("kind"), s.optString("sha256")) },
            )
        }.getOrNull()
    }
}

/** Text people share holds a link somewhere in it, often after a title. */
fun linkIn(text: String?): String? =
    text?.let { Regex("""https?://[^\s<>"']+""").find(it)?.value?.trimEnd('.', ',', ')', ']', '!', ';') }

/** Under a height limit a format of unknown height, often the bare sound, sorts as small
 * enough and wins; a real picture is asked for first. */
const val CAPPED = "bv*[height>0]+ba/b[height>0]/bv*+ba/b"

/** The arguments that decide what is downloaded. Kept pure, so it can be tested. */
fun arguments(kind: Kind, list: Boolean, items: String = "", archive: String? = null, height: Int = 0): List<Pair<String, String?>> = buildList {
    when {
        // A height picked from the list: the nearest one, H.264 where it has one.
        height > 0 && !kind.audio -> { add("-f" to CAPPED); add("-S" to "res:$height,vcodec:h264,fps,acodec:aac,channels:2"); add("--merge-output-format" to "mp4") }
        else -> when (kind) {
        // What every phone, chat and TV plays: H.264 picture, AAC sound.
        // A file is not read by the engine; a link that stopped being one is tried as a video.
        Kind.Best, Kind.File -> { add("-f" to "bv*+ba/b"); add("-S" to "vcodec:h264,res,fps,acodec:aac"); add("--merge-output-format" to "mp4") }
        Kind.Max -> { add("-f" to "bv*+ba/b"); add("-S" to "res,fps,hdr:SDR"); add("--merge-output-format" to "mp4/mkv") }
        Kind.P720, Kind.P480 -> { add("-f" to CAPPED); add("-S" to "vcodec:h264,res:${kind.height},acodec:aac"); add("--merge-output-format" to "mp4") }
        Kind.Mp3 -> { add("-f" to "ba/b"); add("-S" to "channels:2"); add("-x" to null); add("--audio-format" to "mp3"); add("--audio-quality" to "0") }
        Kind.M4a -> { add("-f" to "ba[acodec^=mp4a]/ba/b"); add("-S" to "channels:2"); add("-x" to null); add("--audio-format" to "m4a") }
        }
    }
    if (kind.audio) { add("--embed-thumbnail" to null); add("--convert-thumbnails" to "jpg") }
    add("--embed-metadata" to null)
    addAll(common(list, items, archive))
}

private fun common(list: Boolean, items: String, archive: String?) = buildList<Pair<String, String?>> {
    add("--no-mtime" to null)
    add("-N" to "4")
    add((if (list) "--yes-playlist" else "--no-playlist") to null)
    itemsIn(items)?.takeIf { list && it.isNotEmpty() }?.let { add("--playlist-items" to it) }
    if (archive != null) add("--download-archive" to archive)
    // A slow or patchy network: many tries, each waiting longer; what arrived stays in .part files.
    add("--retries" to "20")
    add("--fragment-retries" to "20")
    add("--retry-sleep" to "exp=1:30")
    add("--socket-timeout" to "30")
    // Sites slow down one long request; ten-megabyte pieces keep the full speed.
    add("--http-chunk-size" to "10M")
}

/**
 * After a stop, the stream that was being saved is asked for first, so what arrived of it
 * is used; a site can rank its streams differently the next time. When that stream is gone,
 * the usual choice follows.
 */
fun pinned(args: List<Pair<String, String?>>, was: String?): List<Pair<String, String?>> {
    if (was.isNullOrBlank() || !was.all { it.isLetterOrDigit() || it in "+-_." }) return args
    return args.map { (k, v) -> if (k == "-f") k to "$was/$v" else k to v }
}

/** Only asks what a playlist holds: its name and one link per line. */
fun listArguments(items: String): List<Pair<String, String?>> = buildList {
    add("--flat-playlist" to null)
    add("--yes-playlist" to null)
    itemsIn(items)?.takeIf { it.isNotEmpty() }?.let { add("--playlist-items" to it) }
    add("--print" to "%(playlist_title|)s\t%(url,webpage_url)s")
    add("--socket-timeout" to "30")
}

/** The answer to that: the name of the playlist and the links in it. */
fun linksIn(out: String): Pair<String, List<String>> {
    val rows = out.lines().filter { '\t' in it }.map { it.substringBeforeLast('\t').trim() to it.substringAfterLast('\t').trim() }
        .filter { (_, url) -> url.startsWith("https://") || url.startsWith("http://") }
    return rows.firstOrNull()?.first.orEmpty() to rows.map { it.second }
}

/** The same without ffmpeg: picture and sound arrive as two files and are joined
 * afterwards, so both have to be what Android's own engine can put into an MP4. */
fun plainArguments(kind: Kind, list: Boolean, items: String = "", archive: String? = null, height: Int = 0): List<Pair<String, String?>> = buildList {
    if (kind.audio) add("-f" to "ba[ext=m4a]/ba[acodec^=mp4a]/ba/b")
    else {
        // Without ffmpeg both stay separate files, but only as a pair, so no sound gets lost.
        add("-f" to "bv[vcodec^=avc1]+ba[acodec^=mp4a]/b[vcodec^=avc1]/bv[vcodec^=avc1]+ba[ext~='^(m4a|mp4)\$']/b[ext=mp4]/b/bv+ba")
        val h = height.takeIf { it > 0 } ?: kind.height
        add("-S" to (if (h != null) "res:$h,fps,channels:2" else "res,fps,channels:2"))
    }
    add("--fixup" to "never")
    addAll(common(list, items, archive))
}

const val BUSY = "The site is busy right now. It tries again by itself."

/** The last lines of the engine's report, in words for people. */
fun explain(raw: String): String {
    val line = raw.lines().lastOrNull { it.contains("ERROR") } ?: raw.lines().lastOrNull { it.isNotBlank() } ?: ""
    val t = line.substringBefore("please report this").lowercase()
    return when {
        "drm" in t -> "The site encrypts this one, so it cannot be saved."
        "not a bot" in t || "captcha" in t || "ip address is blocked" in t -> "The site is blocking downloads right now. Try again later."
        "private" in t || "log in" in t || "login" in t || "sign in" in t || "logged" in t || "cookies" in t -> "The site only shows this after signing in."
        "country" in t || "geo" in t -> "It is not available in your country."
        "unsupported url" in t || "no video" in t -> "No video was found at that link."
        "site is busy" in t || "429" in t || "too many requests" in t || "503" in t -> BUSY
        "unavailable" in t || "removed" in t || "404" in t || "not exist" in t -> "It is no longer there."
        listOf("unable to resolve", "network", "timed out", "connection", "nodename", "errno 7", "errno 8", "getaddrinfo", "name resolution", "unreachable", "unable to download webpage", "incomplete read").any { it in t } -> "The connection was lost. Try again."
        "space" in t && "left" in t -> "There is no space left on this phone."
        else -> line.substringAfter("ERROR:").replace(Regex("""^\s*\[[^]]+]\s*\S+:\s*"""), "").substringBefore("; please report").trim().take(160).ifBlank { "It did not work. Try again." }
    }
}
