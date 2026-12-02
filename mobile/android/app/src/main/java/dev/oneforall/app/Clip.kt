package dev.oneforall.app

import android.app.PendingIntent
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Build
import android.service.quicksettings.TileService
import android.view.textclassifier.TextClassifier
import androidx.annotation.RequiresApi
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import java.security.MessageDigest

/** The link someone copied. Android lets only the app in front look. */
object Clip {
    /** A copied link that is on offer. Never written down; only a hash of the last one is. */
    var offer by mutableStateOf<String?>(null)
    private var seen = 0L

    private fun manager(c: Context) = c.getSystemService(ClipboardManager::class.java)

    fun link(c: Context): String? {
        val m = manager(c)
        if (m.primaryClipDescription?.hasMimeType("text/*") != true) return null
        return runCatching { linkIn(m.primaryClip?.getItemAt(0)?.text?.toString()) }.getOrNull()
    }

    /** Looks once at what was copied, and only when it may be a link. */
    fun look(c: Context) {
        val d = manager(c).primaryClipDescription ?: return
        if (Build.VERSION.SDK_INT >= 26) { if (d.timestamp == seen) return; seen = d.timestamp }
        if (Build.VERSION.SDK_INT >= 33 && d.extras?.getBoolean(ClipDescription.EXTRA_IS_SENSITIVE) == true) return
        if (Build.VERSION.SDK_INT >= 31 && d.classificationStatus == ClipDescription.CLASSIFICATION_COMPLETE && d.getConfidenceScore(TextClassifier.TYPE_URL) <= 0f) return
        val url = link(c) ?: return
        val prefs = c.getSharedPreferences("clip", 0)
        val hash = hashOf(url)
        if (prefs.getString("offered", null) == hash || prefs.getString("taken", null) == hash) return
        prefs.edit().putString("offered", hash).apply()
        offer = url
    }

    /** A link that is downloaded anyway need not be offered. */
    fun taken(c: Context, url: String) {
        c.getSharedPreferences("clip", 0).edit().putString("taken", hashOf(url)).apply()
        if (offer == url) offer = null
    }

    private fun hashOf(text: String) = MessageDigest.getInstance("SHA-256").digest(text.toByteArray()).joinToString("") { "%02x".format(it) }

    /** Opens the share sheet with the copied link. Other apps cannot: this way in is not exported. */
    fun intent(c: Context): Intent = Intent(Intent.ACTION_MAIN).setComponent(ComponentName(c, COPIED)).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)

    const val COPIED = "dev.oneforall.app.Copied"
}

class CopiedTile : TileService() {
    override fun onClick() { if (isLocked) unlockAndRun(::open) else open() }

    @Suppress("DEPRECATION")
    @android.annotation.SuppressLint("StartActivityAndCollapseDeprecated")
    private fun open() {
        if (Build.VERSION.SDK_INT >= 34) collapse() else startActivityAndCollapse(Clip.intent(this))
    }

    @RequiresApi(34)
    private fun collapse() = startActivityAndCollapse(PendingIntent.getActivity(this, 0, Clip.intent(this), PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
}
