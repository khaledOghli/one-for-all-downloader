package dev.oneforall.app

import android.app.AlarmManager
import android.app.PendingIntent
import android.app.job.JobInfo
import android.app.job.JobScheduler
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.Uri
import android.os.*
import android.system.Os
import android.system.OsConstants
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.yausername.youtubedl_android.YoutubeDL
import com.yausername.youtubedl_android.YoutubeDLRequest
import java.io.File
import java.io.FileInputStream
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import kotlin.concurrent.thread

/** Does one thing after the other. Everything but the work itself happens on the main thread. */
object Queue {
    /** What keeps the app alive while there is something to do. */
    interface Host { fun idle() }

    private class Halted : Exception()
    /** A file found dangerous: kept back until the person says "Save anyway". */
    private class Dangerous(message: String) : Exception(message)

    private const val MARK = "~ofa~"
    private const val JOB = 1
    private val main = Handler(Looper.getMainLooper())
    private val worker = Executors.newSingleThreadExecutor()
    private lateinit var app: Context
    private var host: Host? = null
    private var current: String? = null
    private var lock: PowerManager.WakeLock? = null
    private var watching: ConnectivityManager.NetworkCallback? = null
    @Volatile private var halt = false
    /** Halted to go on later, so what has arrived is kept. */
    @Volatile private var later = false

    /** Files another app lent. They stay readable through this, also when that app takes them back. */
    val lent = ConcurrentHashMap<String, ParcelFileDescriptor>()
    var noWifi by mutableStateOf(false)
        private set
    var paused by mutableStateOf(false)
        private set
    /** No network at all: what downloads waits, and the waiting counts as no try. */
    var offline by mutableStateOf(false)
        private set
    val working get() = current != null

    fun open(c: Context) {
        app = c.applicationContext
        Store.open(app)
        paused = Settings(app).paused
        tidy()
    }

    /** Waits before each new try after a connection that came and went; together about an hour. */
    private val RETRIES = longArrayOf(15_000, 45_000, 120_000, 300_000, 600_000, 1_200_000, 1_800_000)
    private const val DAY = 24 * 3600_000L
    private var tidied = false

    /**
     * Once a run: moves the work of older versions out of the cache, which Android empties
     * when space runs low, tells how much each unfinished download kept, and deletes what
     * no download needs any more. A failed one keeps its part for two weeks, for Try again.
     */
    private fun tidy() {
        if (tidied) return
        tidied = true
        val old = File(app.cacheDir, "work")
        if (old.isDirectory && !root.exists()) old.renameTo(root)
        val now = System.currentTimeMillis()
        val jobs = Store.jobs.associate { it.id to it.state }
        thread {
            val sizes = HashMap<String, Long>()
            for (dir in root.listFiles().orEmpty()) {
                val state = jobs[dir.name]
                val wanted = state == State.Waiting || state == State.Running || state == State.Paused || state == State.Failed && now - dir.lastModified() < 14 * DAY
                if (wanted) sizes[dir.name] = keptIn(dir) else dir.deleteRecursively()
            }
            main.post { for ((id, n) in sizes) Store.update(id, keep = false) { if (it.kept == n) it else it.copy(kept = n) } }
        }
    }

    // ---- what people ask for ------------------------------------------------------

    fun add(c: Context, job: Job) { open(c); Store.add(job); start() }

    /** Begins when something is due; until then an alarm waits for it. */
    fun start() {
        if (current != null) return
        noWifi = !free()
        arm()
        val due = Store.due(System.currentTimeMillis())
        if (paused || due.isEmpty()) return
        if (due.any { it.recipe != null || !noWifi } && Downloads.start(app)) return
        if (app.getSystemService(JobScheduler::class.java).getPendingJob(JOB) == null) schedule()
    }

    fun cancel(id: String) {
        Store.update(id) { it.copy(state = State.Canceled, line = "") }
        if (current == id) { halt = true; Engine.stop(id) } else forget(id)
        arm()
    }

    fun remove(id: String) { forget(id); Store.remove(id); arm() }

    fun again(id: String) { Store.update(id) { it.copy(state = State.Waiting, error = "", start = 0, tries = 0) }; start() }

    /** Halts it and keeps what arrived, to go on from there. */
    fun hold(id: String) {
        Store.update(id) { it.copy(state = State.Paused, line = "") }
        if (current == id && !halt) { later = true; halt = true; Engine.stop(id) }
        arm()
    }

    /** Saves a file that was kept back as dangerous, because the person chose so. */
    fun keepAnyway(id: String) { Store.update(id) { it.copy(state = State.Waiting, error = "", start = 0, tries = 0, risky = true) }; start() }

    fun resume(id: String) { Store.update(id) { it.copy(state = State.Waiting, error = "", start = 0, tries = 0) }; start() }

    fun startNow(id: String) { Store.update(id) { it.copy(start = 0) }; start() }

    fun front(id: String) {
        val first = Store.jobs.filter { it.state == State.Waiting }.minOfOrNull { it.rank } ?: return
        Store.update(id) { it.copy(rank = first - 1) }
    }

    fun pause(on: Boolean) {
        Settings(app).paused = on
        paused = on
        if (on) { interrupt(); arm() } else start()
    }

    /** The network that is allowed was changed. */
    fun changed() { noWifi = !free(); if (current != null) network() else { app.getSystemService(JobScheduler::class.java).cancel(JOB); start() } }

    // ---- starting by itself ---------------------------------------------------------

    /** After the phone was switched on. */
    fun begin() { arm(); schedule() }

    /** For the next planned item. One alarm is at most ten minutes late but waits while the
     * phone sleeps deeply; the other wakes it even then, and may be later. */
    private fun arm() {
        val alarms = app.getSystemService(AlarmManager::class.java)
        val at = if (paused) null else Store.planned(System.currentTimeMillis())
        val (soon, sure) = List(2) { PendingIntent.getBroadcast(app, it, Intent(app, Alarm::class.java), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT) }
        if (at == null) { alarms.cancel(soon); alarms.cancel(sure); return }
        alarms.setWindow(AlarmManager.RTC_WAKEUP, at, 600_000, soon)
        alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, at, sure)
    }

    /** New Android versions start nothing in the background without this, and it waits for the right network. */
    fun schedule() {
        val due = Store.due(System.currentTimeMillis())
        if (paused || due.isEmpty()) return
        val network = when { due.any { it.recipe != null } -> JobInfo.NETWORK_TYPE_NONE; Settings(app).wifiOnly -> JobInfo.NETWORK_TYPE_UNMETERED; else -> JobInfo.NETWORK_TYPE_ANY }
        val job = JobInfo.Builder(JOB, ComponentName(app, Later::class.java)).setRequiredNetworkType(network).setPersisted(true)
        if (Build.VERSION.SDK_INT >= 33) job.setPriority(JobInfo.PRIORITY_HIGH)
        // Without any condition Android refuses a job that is not needed at once.
        if (network == JobInfo.NETWORK_TYPE_NONE) job.setMinimumLatency(1)
        runCatching { app.getSystemService(JobScheduler::class.java).schedule(job.build()) }.onFailure { android.util.Log.w("OneForAll", "not scheduled: ${it.message}") }
    }

    fun attach(h: Host) {
        val before = host
        host = h
        if (before != null && before !== h) before.idle()
        if (watching == null) {
            val m = app.getSystemService(ConnectivityManager::class.java)
            val w = object : ConnectivityManager.NetworkCallback() {
                override fun onCapabilitiesChanged(network: Network, c: NetworkCapabilities) { main.post(::network) }
                override fun onLost(network: Network) { main.post(::network) }
            }
            runCatching { m.registerDefaultNetworkCallback(w) }.onSuccess { watching = w }
        }
        next()
    }

    fun detach(h: Host) {
        if (host !== h) return
        host = null
        watching?.let { runCatching { app.getSystemService(ConnectivityManager::class.java).unregisterNetworkCallback(it) } }
        watching = null
        interrupt()
    }

    private fun network() {
        offline = !online()
        val job = current?.let(Store::get)
        if (job != null && job.recipe == null && !free()) interrupt() else next()
    }

    /**
     * Android does not always say when the network goes (some phones send no "lost" for
     * minutes), so while something downloads the connection is also looked at every few
     * seconds. Two misses in a row stop it: a switch from Wi-Fi to mobile data is shorter.
     */
    private var misses = 0
    private val watch = object : Runnable {
        override fun run() {
            val job = current?.let(Store::get) ?: return
            if (job.recipe != null || halt) return
            misses = if (online()) 0 else misses + 1
            offline = misses > 0
            if (misses >= 2) interrupt() else main.postDelayed(this, 3000)
        }
    }

    /** Some network that reaches the internet, whatever kind. */
    private fun online(): Boolean {
        val m = app.getSystemService(ConnectivityManager::class.java)
        return m.getNetworkCapabilities(m.activeNetwork)?.hasCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET) == true
    }

    /** Stops what is running, to go on with it later. */
    fun interrupt() {
        val id = current ?: return
        if (halt) return
        later = true
        halt = true
        Engine.stop(id)
    }

    private fun free(): Boolean {
        if (!Settings(app).wifiOnly) return true
        val m = app.getSystemService(ConnectivityManager::class.java)
        return m.getNetworkCapabilities(m.activeNetwork)?.hasCapability(NetworkCapabilities.NET_CAPABILITY_NOT_METERED) == true
    }

    private fun next() {
        if (current != null) return
        arm()
        val due = Store.due(System.currentTimeMillis())
        val free = free()
        noWifi = !free
        val online = online()
        offline = !online
        if (host == null) return
        val job = if (paused) null else due.firstOrNull { it.recipe != null || free && online }
        if (job == null) {
            val h = host
            h?.let { detach(it); it.idle() }
            return schedule()
        }
        current = job.id
        halt = false
        later = false
        misses = 0
        main.removeCallbacks(watch)
        if (job.recipe == null) main.postDelayed(watch, 3000)
        lock = app.getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "oneforall:download").apply { acquire(6 * HOUR) }
        // With something kept it goes on from there, so the bar does not jump back.
        Store.update(job.id) { it.copy(state = State.Running, percent = if (it.kept > 0) it.percent else 0f, line = if (it.kept > 0) "Going on from what arrived" else "Getting ready", error = "") }
        val begun = System.currentTimeMillis()
        worker.execute {
            val result = runCatching { if (job.recipe != null) convert(job, job.recipe) else download(job) }
            main.post {
                current = null
                main.removeCallbacks(watch)
                lock?.let { if (it.isHeld) it.release() }
                settle(job.id, result, begun)
                next()
            }
        }
    }

    private fun settle(id: String, result: Result<List<Pair<Uri, String>>>, begun: Long) {
        val why = result.exceptionOrNull()
        if (why == null || !later) lent.remove(id)?.let { runCatching { it.close() } }
        // What the work folder still holds: nothing after a success or Stop.
        Store.update(id, keep = false) { it.copy(kept = keptIn(folder(id))) }
        val job = Store.get(id) ?: return
        if (why != null && later && job.state != State.Canceled) return Store.update(id) { it.copy(state = if (it.state == State.Paused) State.Paused else State.Waiting, line = "") }
        if (why != null && job.state == State.Canceled) return Store.update(id) { it.copy(line = "") }
        if (why != null) android.util.Log.w("OneForAll", "failed: ${why.message}")
        val made = result.getOrDefault(emptyList())
        val files = job.files + made.map { it.first.toString() }
        val mime = made.firstOrNull()?.let { Saver.mimeOf(it.second) } ?: job.mime
        if (job.left.isNotEmpty()) {
            val rest = job.left.drop(1)
            val lost = job.lost + if (why != null) 1 else 0
            if (rest.isNotEmpty()) {
                // What was saved before takes no turn.
                val start = if (why == null && made.isEmpty()) 0 else nextDrip(if (job.start > 0) job.start else begun, job.every, System.currentTimeMillis())
                return Store.update(id) { it.copy(state = if (it.state == State.Canceled) it.state else State.Waiting, left = rest, lost = lost, files = files, mime = mime, start = start, line = "") }
            }
            Store.update(id) { it.copy(left = rest, lost = lost, files = files) }
        }
        if (why != null && files.isEmpty() && lostConnection(why) && !online()) {
            // No network at all: it waits for one, however long, and that is no try.
            return Store.update(id) { it.copy(state = State.Waiting, start = 0, error = explain(why.message.orEmpty()), line = "") }
        }
        if (why != null && files.isEmpty() && lostConnection(why) && job.tries < RETRIES.size) {
            // A slow or patchy network: it goes on by itself a little later.
            val at = System.currentTimeMillis() + RETRIES[job.tries]
            return Store.update(id) { it.copy(state = State.Waiting, start = at, tries = it.tries + 1, error = explain(why.message.orEmpty()), line = "") }
        }
        if (why != null && files.isEmpty()) {
            val text = if (why is Dangerous) why.message.orEmpty() else explain(why.message.orEmpty())
            Store.update(id) { it.copy(state = State.Failed, error = text, line = "") }
            return Downloads.notify(app, id.hashCode(), "Could not be saved", text, Intent(app, MainActivity::class.java))
        }
        val name = made.firstOrNull()?.second
        val title = if (job.total > 0 || name == null) job.title.ifBlank { job.url } else name.substringBeforeLast('.')
        val detail = files.singleOrNull()?.let { describe(app, Uri.parse(it), mime) }.orEmpty()
        Store.update(id) { it.copy(state = State.Done, title = title, files = files, mime = mime, line = "", percent = 100f, detail = detail) }
        if (files.isEmpty()) Downloads.notify(app, id.hashCode(), "Nothing new", title, Intent(app, MainActivity::class.java))
        else Downloads.notify(app, id.hashCode(), "Saved", name ?: title, Downloads.openIntent(app, Uri.parse(files.last()), mime) ?: Intent(app, MainActivity::class.java))
    }

    /** "MP4 · 1080p · 85 MB" for a saved file. */
    private fun describe(c: Context, uri: Uri, mime: String): String = runCatching {
        val bytes = c.contentResolver.openFileDescriptor(uri, "r")?.use { it.statSize } ?: 0L
        val size = android.text.format.Formatter.formatShortFileSize(c, bytes)
        val kind = (c.contentResolver.query(uri, arrayOf(android.provider.OpenableColumns.DISPLAY_NAME), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) else null } ?: "").substringAfterLast('.', "").uppercase()
        if (!mime.startsWith("video/")) return@runCatching listOf(kind, size).filter { it.isNotBlank() }.joinToString(" · ")
        val r = android.media.MediaMetadataRetriever()
        val short = try {
            r.setDataSource(c, uri)
            val w = r.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_VIDEO_WIDTH)?.toIntOrNull() ?: 0
            val h = r.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_VIDEO_HEIGHT)?.toIntOrNull() ?: 0
            minOf(w, h)
        } finally { r.release() }
        listOf(kind, if (short > 0) "${short}p" else "", size).filter { it.isNotBlank() }.joinToString(" · ")
    }.getOrDefault("")

    // ---- the work, on its own thread --------------------------------------------------

    /** Not the cache: Android empties that when space runs low, and the parts would be lost. */
    private val root get() = File(app.noBackupFilesDir, "work")
    private fun folder(id: String) = File(root, id)

    /** What arrived; the engine's own notes start with a dot. A file's part is as big as the
     * whole file from the start, so its own notes tell how much of it is there. */
    private fun keptIn(dir: File): Long = Files.kept(dir) + dir.walkTopDown().filter { it.isFile && !it.name.startsWith(".") && !(it.name == "file.part" && File(dir, ".file").exists()) }.sumOf { it.length() }

    private fun forget(id: String) {
        lent.remove(id)?.let { runCatching { it.close() } }
        val dir = folder(id)
        if (dir.exists()) thread { dir.deleteRecursively() }
    }

    private fun check() { if (halt) throw Halted() }

    private inline fun <T> inFolder(id: String, work: (File) -> T): T {
        val dir = folder(id).apply { mkdirs() }
        var keep = false
        try {
            Engine.prepare(app)
            check()
            return work(dir)
        } catch (e: Throwable) {
            // Unless it was stopped for good, it goes on later from what arrived.
            keep = !halt
            throw e
        } finally {
            if (halt) Engine.sweep(dir)
            if (!later && !keep) dir.deleteRecursively()
        }
    }

    private fun lostConnection(e: Throwable) = explain(e.message.orEmpty()).let { it == explain("connection") || it == BUSY }

    private fun say(id: String, change: (Job) -> Job) { main.post { Store.update(id, keep = false, change = change) } }

    /** Its own list of what was saved, in the way the engine keeps one. */
    private val archive get() = File(app.filesDir, "saved.txt")

    private fun download(asked: Job): List<Pair<Uri, String>> = inFolder(asked.id) { work ->
        if (asked.kind == Kind.File) return@inFolder file(asked, work)
        val plain = !Engine.ffmpegRuns
        var url = asked.url
        var list = asked.list
        if (asked.list && asked.every > 0) {
            val left = asked.left.ifEmpty { links(asked) }
            url = left.first()
            list = false
        }
        val known = File(work, ".archive").takeIf { asked.skip }
        if (known != null && !known.exists()) runCatching { if (archive.exists()) archive.copyTo(known) else known.createNewFile() }
        val saved = File(work, ".saved")
        fun made() = work.listFiles().orEmpty().filter { it.isFile && !it.name.startsWith(".") && it.extension.lowercase() !in listOf("part", "ytdl", "jpg", "webp", "png") && it.length() > 0 }
        // One video: which stream it saves is written down, so going on later asks for the same one.
        val pin = File(work, ".format").takeIf { !list && !asked.list }
        val started = work.listFiles().orEmpty().any { it.isFile && !it.name.startsWith(".") }
        val was = pin?.takeIf { started && it.exists() }?.readLines()?.lastOrNull { it.isNotBlank() }?.trim()
        if (!started) pin?.delete()
        val attempts = listOfNotNull(emptyList(), listOf("--force-ipv4" to null, "--extractor-retries" to "3"), if (list) null else listOf("--force-generic-extractor" to null))
        var failure: Throwable? = null
        for (extra in attempts) {
            val request = YoutubeDLRequest(url)
            pinned(if (plain) plainArguments(asked.kind, list, asked.items, known?.path, asked.height) else arguments(asked.kind, list, asked.items, known?.path, asked.height), was).plus(extra).forEach { (k, v) -> if (v == null) request.addOption(k) else request.addOption(k, v) }
            request.addOption("-o", "${work.path}/%(title).120B${if (plain) "$MARK%(id).40B.%(format_id)s" else ""}.%(ext)s")
            request.addCommands(listOf("--print-to-file", "after_move:%(extractor_key)s %(id)s", saved.path))
            if (pin != null) request.addCommands(listOf("--print-to-file", "before_dl:%(format_id)s", pin.path))
            if (plain && asked.kind == Kind.Mp3) {
                request.addOption("--write-thumbnail")
                request.addCommands(listOf("--print-to-file", "after_move:%(id).40B\t%(artist,uploader|)s\t%(title)s", File(work, ".names").path))
            }
            try {
                YoutubeDL.getInstance().execute(request, asked.id) { percent, eta, line -> show(asked.id, percent, eta, line) }
                failure = null
                break
            } catch (e: Throwable) {
                check()
                failure = e
                // Another way only helps when the reader or the network is the problem.
                val text = e.message.orEmpty()
                if (listOf("DRM", "Private", "sign in", "Sign in", "login", "country").any { it in text }) break
                // Without a network no other way works; with one, only IPv4 might.
                if (lostConnection(e) && (!online() || extra.any { it.first == "--force-ipv4" })) break
                // A playlist is not lost because some of it cannot be had.
                if (list && made().isNotEmpty() && " unavailable" in text) break
            }
        }
        check()
        val made = made()
        // Started at once from Share: perhaps a file and not a video at all.
        val remote = if (made.isEmpty() && !list && failure?.message.orEmpty().contains("Unsupported URL", true)) Files.probe(asked.url) else null
        if (remote != null) {
            say(asked.id) { it.copy(kind = Kind.File, title = it.title.ifBlank { remote.name }) }
            return@inFolder file(asked.copy(kind = Kind.File), work)
        }
        if (made.isEmpty() || !list) failure?.let { throw it }
        if (made.isEmpty() && known != null) return@inFolder emptyList()
        check(made.isNotEmpty()) { "ERROR: The site answered, but there was nothing to save" }
        say(asked.id) { it.copy(line = "Saving", percent = 100f) }
        val ready = if (plain) join(asked, made, File(work, "joined").apply { mkdirs() }) else made
        val kept = ready.map { Saver.save(app, it, asked.kind.audio) }
        runCatching { remember(saved) }
        kept
    }

    /** Any file from a link, checked before it is handed over (docs/SAFETY.md). */
    private fun file(job: Job, work: File): List<Pair<Uri, String>> {
        say(job.id) { it.copy(line = "Looking at the file") }
        val r = Files.probe(job.url, sure = true) ?: error("ERROR: The link no longer leads to a file")
        val got = Files.download(r, work, { halt }) { done, total, speed -> fileStep(job.id, done, total, speed) }
        check()
        say(job.id) { it.copy(line = "Checking the file", percent = 100f) }
        val s = Safety.inspect(got, r.name, r.https)
        main.post { Store.update(job.id) { it.copy(safety = s) } }
        if (s.level == Level.Danger && !job.risky) throw Dangerous("Not saved: ${s.reasons.first()}")
        say(job.id) { it.copy(line = "Saving") }
        return listOf(Saver.save(app, got, false))
    }

    private fun fileStep(id: String, done: Long, total: Long?, speed: Long) {
        if (often()) return
        val percent = total?.let { done * 100f / maxOf(it, 1) } ?: 0f
        val left = if (total != null && speed > 0) (total - done) / speed else -1
        val text = listOfNotNull(
            if (total != null) "${percent.toInt()} %" else bytes(app, done),
            if (speed > 0) "${bytes(app, speed)}/s" else null,
            if (left >= 0) (if (left < 60) "$left s left" else "${left / 60} min left") else null,
        ).joinToString(", ")
        tell(id, percent, text, null)
    }

    private fun remember(saved: File) {
        if (!saved.exists()) return
        val have = if (archive.exists()) archive.readLines().toHashSet() else hashSetOf()
        val new = saved.readLines().filter { ' ' in it }.map { it.substringBefore(' ').lowercase() + " " + it.substringAfter(' ') }.distinct().filter { it !in have }
        if (new.isNotEmpty()) archive.appendText(new.joinToString("\n", postfix = "\n"))
    }

    private fun links(job: Job): List<String> {
        val request = YoutubeDLRequest(job.url)
        listArguments(job.items).forEach { (k, v) -> if (v == null) request.addOption(k) else request.addOption(k, v) }
        say(job.id) { it.copy(line = "Reading the playlist") }
        val (title, links) = linksIn(YoutubeDL.getInstance().execute(request, job.id).out)
        check()
        check(links.isNotEmpty()) { "ERROR: No video was found at that link" }
        main.post { Store.update(job.id) { it.copy(left = links, total = links.size, title = title.ifBlank { it.title }) } }
        return links
    }

    /** What belongs to one video becomes one file. */
    private fun join(job: Job, files: List<File>, to: File): List<File> =
        files.groupBy { it.name.substringBeforeLast('.').substringBeforeLast('.') }.map { (key, parts) ->
            val audio = job.kind.audio
            val name = key.substringBefore(MARK).ifBlank { "video" }
            val single = parts.singleOrNull()
            if (job.kind == Kind.Mp3 && single?.extension != "mp3") {
                val out = File(to, "$name.mp3")
                say(job.id) { it.copy(line = "Making the MP3") }
                Mp3.encode(parts.first(), out, names(to.parentFile!!, key, name), go = ::check, step = { step(job.id, it, "Making the MP3") })
                parts.forEach { it.delete() }
                return@map out
            }
            // One ordinary file is best left exactly as the site made it.
            if (single != null && (isMp4(single) || audio && single.extension != "ts")) {
                return@map File(to, "$name.${if (audio && isMp4(single)) "m4a" else if (isMp4(single)) "mp4" else single.extension}").also { single.renameTo(it) }
            }
            val out = File(to, "$name.${if (audio) "m4a" else "mp4"}")
            runCatching { Muxer.mux(parts, out) }.onFailure { e ->
                android.util.Log.w("OneForAll", "could not join: ${e.message}", e)
                out.delete()
                // Better the file as it came than none.
                check(single != null) { "ERROR: Picture and sound could not be joined on this phone" }
                return@map File(to, "$name.${single!!.extension}").also { single.renameTo(it) }
            }
            out
        }

    /** What the song is called, and its picture, as far as the site told. */
    private fun names(work: File, key: String, title: String): Mp3.Tags {
        val row = File(work, ".names").takeIf { it.exists() }?.readLines().orEmpty().map { it.split('\t') }.firstOrNull { it.size == 3 && it[0] == key.substringAfter(MARK) }
        val picture = work.listFiles().orEmpty().firstOrNull { it.extension in listOf("jpg", "webp", "png") && it.name.substringBeforeLast('.').substringBeforeLast('.') == key && it.length() < 20_000_000 }
        return Mp3.Tags(row?.get(2) ?: title, row?.get(1).orEmpty(), picture?.let { Mp3.cover(it.readBytes()) })
    }

    /** The same for a file on this phone. */
    private fun names(file: File, title: String): Mp3.Tags {
        val r = android.media.MediaMetadataRetriever()
        return try {
            r.setDataSource(file.path)
            Mp3.Tags(r.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_TITLE) ?: title, r.extractMetadata(android.media.MediaMetadataRetriever.METADATA_KEY_ARTIST).orEmpty(), r.embeddedPicture?.let(Mp3::cover))
        } catch (e: Exception) { Mp3.Tags(title) } finally { r.release() }
    }

    private fun isMp4(f: File): Boolean = runCatching { f.inputStream().use { i -> val b = ByteArray(8); i.read(b) == 8 && String(b, 4, 4, Charsets.ISO_8859_1) == "ftyp" } }.getOrDefault(false)

    private fun convert(job: Job, recipe: Recipe): List<Pair<Uri, String>> = inFolder(job.id) { work ->
        val uri = Uri.parse(job.url)
        check(uri.scheme == "content") { "ERROR: Only files from this phone can be converted" }
        say(job.id) { it.copy(line = "Reading the file") }
        val input = File(work, "input")
        val lost = "ERROR: The file can no longer be read. Pick it again."
        if (!input.exists()) {
            val file = runCatching { lent[job.id] ?: app.contentResolver.openFileDescriptor(uri, "r")?.also { lent[job.id] = it } }.getOrNull() ?: error(lost)
            // After a pause it is read from the beginning again.
            runCatching { Os.lseek(file.fileDescriptor, 0, OsConstants.SEEK_SET) }
            val part = File(work, "input.part")
            val from = FileInputStream(file.fileDescriptor)
            part.outputStream().use { o ->
                val buffer = ByteArray(1 shl 20)
                while (true) { check(); val n = from.read(buffer); if (n < 0) break; o.write(buffer, 0, n) }
            }
            part.renameTo(input)
            lent.remove(job.id)?.close()
        }
        check(input.length() > 0) { lost }
        val name = job.title.ifBlank { "video" }
        val out: File
        if (!Engine.ffmpegRuns) {
            out = File(work, "$name ${recipe.label}.${recipe.ext}")
            say(job.id) { it.copy(line = "Converting") }
            runCatching {
                if (recipe == Recipe.Mp3) Mp3.encode(input, out, names(input, name), go = ::check, step = { step(job.id, it) })
                else Muxer.mux(listOf(input), out, listOf(if (recipe.sound) "audio/" else "video/"))
            }.onFailure {
                check()
                android.util.Log.w("OneForAll", "convert: ${it.message}"); error("ERROR: This file could not be converted") }
        } else {
            val media = mediaOf(Engine.tool(app, "ffprobe", probeArguments(input.path), job.id))
            check(media.video != null || media.audio != null) { "ERROR: This file holds nothing that can be converted" }
            check(!recipe.sound || media.audio != null) { "ERROR: This file has no sound" }
            out = File(work, "$name ${recipe.label}.${extensionOf(recipe, media)}")
            val seconds = when (recipe) { Recipe.Fast -> media.seconds / 2; Recipe.Gif -> media.seconds.coerceAtMost(5.0); else -> media.seconds }
            fun run(factor: Double) = Engine.tool(app, "ffmpeg", convertArguments(recipe, media, input.path, out.path, factor), job.id) { line ->
                if (seconds > 0 && line.startsWith("out_time_us=")) line.substringAfter('=').toDoubleOrNull()?.let { step(job.id, (it / 10_000 / seconds).toFloat()) }
            }
            run(1.0)
            if (recipe == Recipe.Fit && out.length() > FIT_BYTES) run(FIT_BYTES * 0.9 / out.length())
        }
        check()
        check(out.length() > 0) { "ERROR: This file could not be converted" }
        say(job.id) { it.copy(line = "Saving", percent = 100f) }
        listOf(Saver.save(app, out, Saver.mimeOf(out.name).startsWith("audio/")))
    }

    // ---- telling how far it is ----------------------------------------------------------

    private var lastShown = 0L
    private fun often(): Boolean {
        val t = SystemClock.elapsedRealtime()
        if (t - lastShown < 400) return true
        lastShown = t
        return false
    }

    private fun step(id: String, percent: Float, doing: String = "Converting") { if (!often()) tell(id, percent.coerceIn(0f, 100f), "$doing, ${percent.toInt().coerceIn(0, 100)} %", null) }

    private fun show(id: String, percent: Float, eta: Long, line: String) {
        if ("Resuming download" in line) android.util.Log.i("OneForAll", line.substringAfter("] ").take(80))
        if (often()) return
        val text = when {
            "[Merger]" in line || "[ExtractAudio]" in line || "[Metadata]" in line -> "Finishing"
            percent <= 0 -> "Starting"
            eta > 0 -> "${percent.toInt()} %, ${if (eta < 60) "$eta s" else "${eta / 60} min"} left"
            else -> "${percent.toInt()} %"
        }
        tell(id, percent, text, Regex("""Destination: .*/(.+?)(\.f\d+)?\.\w+$""").find(line)?.groupValues?.get(1)?.substringBefore(MARK))
    }

    private fun tell(id: String, percent: Float, text: String, title: String?) = main.post {
        Store.update(id, keep = false) { it.copy(percent = percent.coerceIn(0f, 100f), line = text, title = if (title != null && it.total == 0) title else it.title) }
        val job = Store.get(id) ?: return@post
        if (current == id && job.state == State.Running) Downloads.progress(app, job.title.ifBlank { job.url }, percent, id)
    }
}
