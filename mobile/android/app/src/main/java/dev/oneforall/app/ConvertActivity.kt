package dev.oneforall.app

import android.content.Context
import android.content.Intent
import android.media.MediaExtractor
import android.media.MediaFormat
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.OpenableColumns
import android.text.format.DateUtils
import android.text.format.Formatter
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import kotlin.concurrent.thread

/** Makes another file out of one on the phone: picked here, or sent by another app. */
class ConvertActivity : ComponentActivity() {
    private class Picked(val uri: Uri, val name: String, val size: Long, val media: Media?)

    private var picked by mutableStateOf<Picked?>(null)
    private var reading by mutableStateOf(false)
    private var chosen: (() -> Unit)? = null
    private val ask = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { chosen?.invoke() }
    private val pick = registerForActivityResult(ActivityResultContracts.OpenDocument()) { uri ->
        if (uri != null) {
            runCatching { contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION) }
            look(uri)
        }
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        Queue.open(this)
        sent(intent)?.let(::look)
        setContent { Look { Screen() } }
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        sent(intent)?.let(::look)
    }

    @Suppress("DEPRECATION")
    private fun sent(i: Intent): Uri? = runCatching {
        when (i.action) {
            Intent.ACTION_VIEW -> i.data
            Intent.ACTION_SEND -> if (Build.VERSION.SDK_INT >= 33) i.getParcelableExtra(Intent.EXTRA_STREAM, Uri::class.java) else i.getParcelableExtra(Intent.EXTRA_STREAM)
            else -> null
        }
    }.getOrNull()

    private fun look(uri: Uri) {
        // Other apps may name anything; only what Android itself hands out is opened.
        if (uri.scheme != "content") return nope()
        reading = true
        val c: Context = applicationContext
        thread {
            val (name, size) = runCatching {
                c.contentResolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE), null, null, null)?.use { if (it.moveToFirst()) it.getString(0) to it.getLong(1) else null }
            }.getOrNull() ?: ("" to 0L)
            val opens = runCatching { c.contentResolver.openFileDescriptor(uri, "r")?.use { true } }.getOrNull() == true
            val media = if (opens) inside(c, uri) else null
            // A zip, an app or a document has nothing to convert: it is not taken in at all.
            val type = runCatching { c.contentResolver.getType(uri) }.getOrNull().orEmpty()
            val sound = media != null || type.startsWith("video/") || type.startsWith("audio/") || Safety.ext(name) in MEDIA
            runOnUiThread {
                reading = false
                if (!opens) nope() else if (!sound) nope("Only videos and sounds can be converted. $name is neither.") else picked = Picked(uri, safeName(name), size, media)
            }
        }
    }

    private fun nope(why: String = "That file cannot be read") {
        Toast.makeText(this, why, Toast.LENGTH_LONG).show()
        if (picked == null && intent.action in listOf(Intent.ACTION_VIEW, Intent.ACTION_SEND)) finish()
    }

    /** What Android itself sees in the file. Null when it does not know that kind. */
    private fun inside(c: Context, uri: Uri): Media? {
        val x = MediaExtractor()
        return try {
            x.setDataSource(c, uri, null)
            var m = Media()
            for (i in 0 until x.trackCount) {
                val f = x.getTrackFormat(i)
                val mime = f.getString(MediaFormat.KEY_MIME).orEmpty()
                if (f.containsKey(MediaFormat.KEY_DURATION)) m = m.copy(seconds = maxOf(m.seconds, f.getLong(MediaFormat.KEY_DURATION) / 1e6))
                if (mime.startsWith("video/") && m.video == null) m = m.copy(video = mime)
                if (mime.startsWith("audio/") && m.audio == null) m = m.copy(audio = mime)
            }
            m
        } catch (e: Exception) {
            null
        } finally {
            x.release()
        }
    }

    private fun start(p: Picked, r: Recipe) {
        val go = {
            val job = Job(url = p.uri.toString(), kind = Kind.Best, title = p.name, recipe = r)
            runCatching { contentResolver.openFileDescriptor(p.uri, "r") }.getOrNull()?.let { Queue.lent[job.id] = it }
            Queue.add(this, job)
            startActivity(Intent(this, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            finish()
        }
        val need = permissionsNeeded(this)
        if (need.isEmpty()) go() else { chosen = go; ask.launch(need) }
    }

    private fun choose() = runCatching { pick.launch(arrayOf("video/*", "audio/*")) }.onFailure { Toast.makeText(this, "This phone has no file picker", Toast.LENGTH_LONG).show() }

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun Screen() {
        val s = MaterialTheme.colorScheme
        Scaffold(topBar = { TopAppBar(title = { Text("Convert", style = MaterialTheme.typography.titleLarge) }, actions = { TextButton({ finish() }) { Text("Close", color = s.onSurface) } }) }) { pad ->
            Column(Modifier.fillMaxSize().padding(pad).verticalScroll(rememberScrollState()).padding(16.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
                val p = picked
                Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(s.surfaceVariant).padding(16.dp), verticalArrangement = Arrangement.spacedBy(6.dp)) {
                    if (p == null) {
                        Text(if (reading) "Reading the file" else "Make a video smaller, or keep only its sound", style = MaterialTheme.typography.titleMedium)
                        Text("The file on this phone stays as it is. You get a second one.", color = s.onSurfaceVariant)
                    } else {
                        Text(p.name, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleMedium)
                        val length = p.media?.seconds?.takeIf { it >= 1 }?.let { DateUtils.formatElapsedTime(it.toLong()) }
                        Text(listOfNotNull(length, p.size.takeIf { it > 0 }?.let { Formatter.formatShortFileSize(this@ConvertActivity, it) }).joinToString(", "), color = s.onSurfaceVariant)
                    }
                }
                if (p == null) Button({ choose() }, Modifier.fillMaxWidth().heightIn(min = 56.dp), shape = MaterialTheme.shapes.medium, enabled = !reading) { Text("Choose a file") }
                else {
                    // Android may not know a kind of file that ffmpeg does.
                    val all = recipes(p.media ?: Media(video = "?", audio = "?").takeIf { Engine.ffmpegRuns } ?: Media(), Engine.ffmpegRuns)
                    val picture = all.filter { !it.sound }
                    val sound = all.filter { it.sound }
                    if (picture.isNotEmpty() && p.media?.video != null || p.media == null && picture.isNotEmpty()) Part("Video", picture) { start(p, it) }
                    else if (picture.isNotEmpty()) Part("Faster", picture) { start(p, it) }
                    if (sound.isNotEmpty()) Part("Only the sound", sound) { start(p, it) }
                    if (all.isEmpty()) Text("This phone cannot convert this file.", color = s.onSurfaceVariant)
                    else if (!Engine.ffmpegRuns) Text("Making videos smaller does not work on this phone.", color = s.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                    TextButton({ choose() }) { Text("Choose another file", color = s.onSurface) }
                }
            }
        }
    }

    @Composable
    private fun Part(title: String, all: List<Recipe>, pick: (Recipe) -> Unit) {
        Text(title, style = MaterialTheme.typography.titleMedium)
        Tiles(all, { it.label to it.note }, { false }, pick)
    }
}

/** Videos and sounds Android may not know by itself, but the converter reads. */
private val MEDIA = setOf("mp4", "m4v", "mov", "mkv", "webm", "avi", "flv", "ts", "mts", "m2ts", "wmv", "3gp", "mpg", "mpeg", "mp3", "m4a", "aac", "flac", "ogg", "opus", "wav", "wma", "aiff")
