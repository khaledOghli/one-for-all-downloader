package dev.oneforall.app

import android.Manifest
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.runtime.key
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.material3.*
import androidx.compose.runtime.Composable

/** Opens when someone presses Share in a video app and picks One for All, or asks for the copied link. */
class ShareActivity : ComponentActivity() {
    companion object { const val NOW = "dev.oneforall.app.Now" }

    private var chosen: (() -> Unit)? = null
    private val ask = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { chosen?.invoke() }
    private var waiting = false

    /** A second link shared while this sheet is still open: show that one, not the first. */
    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        if (!waiting) shared()
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        Queue.open(this)
        // The tile and the shortcut come in through a door other apps cannot use.
        waiting = componentName.className == Clip.COPIED
        if (!waiting) shared()
    }

    private fun shared() {
        val text = runCatching { intent.getStringExtra(Intent.EXTRA_TEXT) ?: intent.getCharSequenceExtra(Intent.EXTRA_PROCESS_TEXT)?.toString() }.getOrNull()
        val subject = runCatching { intent.getStringExtra(Intent.EXTRA_SUBJECT) ?: intent.getStringExtra(Intent.EXTRA_TITLE) }.getOrNull()
        val url = linkIn(text) ?: linkIn(subject) ?: return nothing("There is no link in what was shared")
        val title = subject?.takeIf { linkIn(it) == null } ?: text.orEmpty().replace(url, "").trim().lines().firstOrNull().orEmpty()
        show(url, title)
    }

    // Only the window people look at may read what was copied.
    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (!hasFocus || !waiting) return
        waiting = false
        show(Clip.link(this) ?: return nothing("No link is copied"), "")
    }

    private fun nothing(why: String) {
        Toast.makeText(this, why, Toast.LENGTH_LONG).show()
        finish()
    }

    private fun show(url: String, title: String) {
        Clip.taken(this, url)
        // "Download now" in the share list never asks; the other entry asks unless told not to.
        if (Settings(this).direct || intent?.component?.className == NOW) start(listOf(Job(url = url, kind = Settings(this).usual, title = title.take(120)))) else setContent { key(url) { Look { Choices(url, title.take(120)) } } }
    }

    private fun start(jobs: List<Job>) {
        val go = {
            jobs.forEach { Queue.add(this, it) }
            val now = System.currentTimeMillis()
            val first = jobs.minOfOrNull { it.start } ?: 0
            Toast.makeText(this, if (jobs.size > 1) "${jobs.size} videos are on the list" else if (first > now) "Starts ${whenText(first, now)}" else "Downloading. You can keep watching.", Toast.LENGTH_SHORT).show()
            finish()
        }
        val need = permissionsNeeded(this)
        if (need.isEmpty()) go() else { chosen = go; ask.launch(need) }
    }

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun Choices(url: String, title: String) {
        ModalBottomSheet(onDismissRequest = ::finish, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) { Ask(url, title, ::start) }
    }
}

fun permissionsNeeded(c: android.content.Context): Array<String> {
    val wanted = buildList {
        if (Build.VERSION.SDK_INT >= 33) add(Manifest.permission.POST_NOTIFICATIONS)
        if (Build.VERSION.SDK_INT <= 28) add(Manifest.permission.WRITE_EXTERNAL_STORAGE)
    }.filter { c.checkSelfPermission(it) != android.content.pm.PackageManager.PERMISSION_GRANTED }
    val prefs = c.getSharedPreferences("asked", 0)
    // Notifications are nice to have: asked for once, then left alone.
    return wanted.filter { it == Manifest.permission.WRITE_EXTERNAL_STORAGE || !prefs.getBoolean(it, false) }
        .onEach { prefs.edit().putBoolean(it, true).apply() }.toTypedArray()
}
