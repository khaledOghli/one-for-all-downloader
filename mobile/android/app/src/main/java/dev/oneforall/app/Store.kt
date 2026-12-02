package dev.oneforall.app

import android.content.Context
import android.net.Uri
import androidx.compose.runtime.mutableStateListOf
import org.json.JSONArray
import java.io.File

/** Everything the app remembers. Only touched from the main thread. */
object Store {
    val jobs = mutableStateListOf<Job>()
    private var file: File? = null

    fun open(context: Context) {
        if (file != null) return
        file = File(context.filesDir, "jobs.json")
        val saved = runCatching { JSONArray(file!!.readText()) }.getOrNull() ?: return
        for (i in 0 until saved.length()) Job.of(saved.getJSONObject(i))?.let {
            // Whatever was running when the app was closed starts over.
            jobs += if (it.state == State.Running) it.copy(state = State.Waiting) else it
        }
    }

    fun add(job: Job) { jobs.add(0, job); save() }
    fun remove(id: String) { jobs.removeAll { it.id == id }; save() }
    fun get(id: String) = jobs.firstOrNull { it.id == id }

    fun update(id: String, keep: Boolean = true, change: (Job) -> Job) {
        val i = jobs.indexOfFirst { it.id == id }
        if (i >= 0) { jobs[i] = change(jobs[i]); if (keep) save() }
    }

    /** What may start now, in the order it is meant to. */
    fun due(now: Long) = jobs.filter { it.state == State.Waiting && it.start <= now }.sortedBy { it.rank }
    /** When the next planned one starts. */
    fun planned(now: Long) = jobs.filter { it.state == State.Waiting && it.start > now }.minOfOrNull { it.start }

    private fun save() {
        val f = file ?: return
        // What still has to be done is never forgotten, however long the list is.
        val all = JSONArray(jobs.filterIndexed { i, job -> i < 500 || job.active }.map { it.toJson() })
        val part = File(f.path + ".part")
        part.writeText(all.toString())
        part.renameTo(f)
    }
}

class Settings(context: Context) {
    private val p = context.getSharedPreferences("settings", 0)
    var usual: Kind
        get() = runCatching { Kind.valueOf(p.getString("kind", null)!!) }.getOrDefault(Kind.Best)
        set(v) = p.edit().putString("kind", v.name).apply()
    var wifiOnly: Boolean
        get() = p.getBoolean("wifi", false)
        set(v) = p.edit().putBoolean("wifi", v).apply()
    /** Start at once when sharing, without the sheet. */
    var direct: Boolean
        get() = p.getBoolean("direct", false)
        set(v) = p.edit().putBoolean("direct", v).apply()
    /** Nothing starts until the person says so. */
    var paused: Boolean
        get() = p.getBoolean("paused", false)
        set(v) = p.edit().putBoolean("paused", v).apply()
    /** A folder the person chose; otherwise Download/One for All. */
    var folder: Uri?
        get() = p.getString("folder", null)?.let(Uri::parse)
        set(v) = p.edit().putString("folder", v?.toString()).apply()
}
