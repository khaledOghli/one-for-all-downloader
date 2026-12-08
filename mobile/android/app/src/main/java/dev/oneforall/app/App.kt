package dev.oneforall.app

import android.app.Application
import com.yausername.ffmpeg.FFmpeg
import com.yausername.youtubedl_android.YoutubeDL
import java.io.File
import java.util.concurrent.ConcurrentHashMap
import kotlin.concurrent.thread

class App : Application()

/** The download engine. Unpacking it takes some seconds after installing. */
object Engine {
    private var ready = false

    /** The ffmpeg that comes with the engine only runs on phones with small memory pages. */
    val ffmpegRuns: Boolean get() = android.system.Os.sysconf(android.system.OsConstants._SC_PAGESIZE) <= 4096

    @Synchronized
    fun prepare(app: android.content.Context) {
        if (ready) return
        YoutubeDL.getInstance().init(app)
        // On 16 KB pages its WebP libraries cannot load, so unpacking 35 MB would be wasted.
        if (ffmpegRuns) FFmpeg.getInstance().init(app)
        ready = true
        refresh(app)
    }

    private val running = ConcurrentHashMap<String, Process>()

    /** Runs ffmpeg or ffprobe the way the engine does, and returns what it wrote. */
    fun tool(app: android.content.Context, name: String, args: List<String>, id: String, line: (String) -> Unit = {}): String {
        val packages = File(app.noBackupFilesDir, "youtubedl-android/packages")
        val builder = ProcessBuilder(listOf(File(app.applicationInfo.nativeLibraryDir, "lib$name.so").path) + args)
        builder.environment()["LD_LIBRARY_PATH"] = listOf("python", "ffmpeg").joinToString(":") { File(packages, "$it/usr/lib").path }
        builder.environment()["TMPDIR"] = app.cacheDir.path
        val p = builder.start().also { running[id] = it }
        try {
            p.outputStream.close()
            val errors = StringBuilder()
            val reader = thread { runCatching { p.errorStream.bufferedReader().forEachLine { if (errors.length < 4000) errors.appendLine(it) } } }
            val out = StringBuilder()
            p.inputStream.bufferedReader().forEachLine { if (out.length < 400_000) out.appendLine(it); line(it) }
            val code = p.waitFor()
            reader.join()
            check(code == 0) { android.util.Log.w("OneForAll", "$name $code: $errors"); "ERROR: " + if ("No space left" in errors) "no space left" else "This file could not be converted" }
            return out.toString()
        } finally {
            running.remove(id)
            // Stopped or not, it must be gone before anything else writes to the same file.
            if (android.os.Build.VERSION.SDK_INT >= 26) p.destroyForcibly() else p.destroy()
            runCatching { p.waitFor() }
        }
    }

    fun stop(id: String) {
        YoutubeDL.getInstance().destroyProcessById(id)
        running[id]?.let { if (android.os.Build.VERSION.SDK_INT >= 26) it.destroyForcibly() else it.destroy() }
    }

    /** Ends what a stopped program had started itself and left behind, such as the ffmpeg of yt-dlp. */
    fun sweep(folder: File) {
        File("/proc").listFiles().orEmpty().forEach { p ->
            val pid = p.name.toIntOrNull() ?: return@forEach
            if (pid == android.os.Process.myPid()) return@forEach
            if (runCatching { folder.path in File(p, "cmdline").readText() }.getOrDefault(false)) android.os.Process.killProcess(pid)
        }
    }

    /** Sites change every week, so the engine looks for a newer one once a day. The Google Play
     *  version may not fetch code itself; there the engine is updated with each app update. */
    private fun refresh(app: android.content.Context) {
        if (BuildConfig.PLAY) return
        val prefs = app.getSharedPreferences("engine", 0)
        val day = 24 * 3600_000L
        if (System.currentTimeMillis() - prefs.getLong("checked", 0) < day) return
        runCatching { YoutubeDL.getInstance().updateYoutubeDL(app, YoutubeDL.UpdateChannel.STABLE) }
            .onSuccess { prefs.edit().putLong("checked", System.currentTimeMillis()).apply() }
            .onFailure { android.util.Log.w("OneForAll", "no update: ${it.message}") }
    }
}
