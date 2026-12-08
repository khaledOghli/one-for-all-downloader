package dev.oneforall.app

import android.content.Context
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import org.json.JSONObject
import java.net.HttpURLConnection
import java.net.URL
import kotlin.concurrent.thread

/** A newer version on the website. The website keeps one small file naming the newest version;
 *  it is read once a day and nothing about the person is sent. The Google Play version is
 *  updated by Google Play instead. */
object Newer {
    private const val LATEST = "https://one-for-all-app.vercel.app/latest.json"
    private const val SITE = "https://one-for-all-app.vercel.app/"

    /** The newer version and its page, until it is put off. */
    var offer by mutableStateOf<Pair<String, String>?>(null)

    fun look(c: Context) {
        if (BuildConfig.PLAY) return
        val prefs = c.getSharedPreferences("newer", 0)
        fun show(version: String?, page: String?) {
            offer = if (version != null && page != null && isNewer(version, BuildConfig.VERSION_NAME) && prefs.getString("later", null) != version) version to page else null
        }
        // What was found last time shows at once, also without a connection.
        show(prefs.getString("version", null), prefs.getString("page", null))
        if (System.currentTimeMillis() - prefs.getLong("checked", 0) < 24 * 3600_000L) return
        thread {
            runCatching {
                val conn = URL(LATEST).openConnection() as HttpURLConnection
                conn.connectTimeout = 10_000; conn.readTimeout = 15_000
                val json = conn.inputStream.bufferedReader().use { JSONObject(it.readText()) }
                val version = json.getString("version")
                val page = json.getString("page").takeIf { it.startsWith(SITE) } ?: SITE
                prefs.edit().putString("version", version).putString("page", page).putLong("checked", System.currentTimeMillis()).apply()
                android.os.Handler(android.os.Looper.getMainLooper()).post { show(version, page) }
            }.onFailure { android.util.Log.i("OneForAll", "no newer version: ${it.message}") }
        }
    }

    fun later(c: Context) {
        offer?.let { c.getSharedPreferences("newer", 0).edit().putString("later", it.first).apply() }
        offer = null
    }

    /** 1.10 is newer than 1.9, and 1.1 equals 1.1.0. */
    fun isNewer(candidate: String, current: String): Boolean {
        fun parts(v: String): List<Long>? = v.trim().removePrefix("v").split('.').map { it.toLongOrNull() ?: return null }
        val a = parts(candidate) ?: return false
        val b = parts(current) ?: return false
        for (i in 0 until maxOf(a.size, b.size)) {
            val x = a.getOrElse(i) { 0 }; val y = b.getOrElse(i) { 0 }
            if (x != y) return x > y
        }
        return false
    }
}
