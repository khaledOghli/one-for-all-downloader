package dev.oneforall.app

import android.app.RecoverableSecurityException
import android.content.ClipboardManager
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.os.Bundle
import android.provider.MediaStore
import androidx.activity.result.IntentSenderRequest
import androidx.core.splashscreen.SplashScreen.Companion.installSplashScreen
import android.widget.Toast
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.ui.semantics.semantics
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.documentfile.provider.DocumentFile
import androidx.lifecycle.Lifecycle
import kotlinx.coroutines.delay
import kotlin.concurrent.thread

class MainActivity : ComponentActivity() {
    private var after: (() -> Unit)? = null
    private val ask = registerForActivityResult(ActivityResultContracts.RequestMultiplePermissions()) { after?.invoke() }
    private var folder by mutableStateOf<Uri?>(null)
    private val pickFolder = registerForActivityResult(ActivityResultContracts.OpenDocumentTree()) { uri ->
        if (uri != null) {
            contentResolver.takePersistableUriPermission(uri, Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_GRANT_WRITE_URI_PERMISSION)
            Settings(this).folder = uri
            folder = uri
        }
    }

    private var deleting: Job? = null
    /** Android's own question, for files this app no longer owns (after reinstalling it). */
    private val confirm = registerForActivityResult(ActivityResultContracts.StartIntentSenderForResult()) { r ->
        val job = deleting ?: return@registerForActivityResult
        deleting = null
        if (r.resultCode == RESULT_OK) Queue.remove(job.id)
    }

    override fun onCreate(savedInstanceState: Bundle?) {
        installSplashScreen()
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        Queue.open(this)
        folder = Settings(this).folder
        // Ready by the time the first link is pasted.
        thread { runCatching { Engine.prepare(applicationContext) } }
        Queue.start()
        Newer.look(applicationContext)
        setContent { Look { Screen() } }
    }

    override fun onWindowFocusChanged(hasFocus: Boolean) {
        super.onWindowFocusChanged(hasFocus)
        if (hasFocus) Clip.look(this)
    }

    private fun start(jobs: List<Job>) {
        // The first one ends up on top.
        val go = { jobs.reversed().forEach { Clip.taken(this, it.url); Queue.add(this, it) } }
        val need = permissionsNeeded(this)
        if (need.isEmpty()) go() else { after = { go() }; ask.launch(need) }
    }

    /** Videos and sound play here; anything else opens in the app that knows it. */
    private fun open(job: Job) {
        val uri = Uri.parse(job.files.first())
        if (job.mime.startsWith("video/") || job.mime.startsWith("audio/")) {
            startActivity(Intent(this, PlayerActivity::class.java).setData(uri).putExtra("title", job.title).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION))
            return
        }
        runCatching { startActivity(checkNotNull(Downloads.openIntent(this, uri, job.mime))) }
            .onFailure { Toast.makeText(this, "No app on this phone opens it, or it was deleted", Toast.LENGTH_LONG).show() }
    }

    private fun share(job: Job) {
        val uris = ArrayList(job.files.map(Uri::parse))
        val i = if (uris.size == 1) Intent(Intent.ACTION_SEND).putExtra(Intent.EXTRA_STREAM, uris[0]) else Intent(Intent.ACTION_SEND_MULTIPLE).putParcelableArrayListExtra(Intent.EXTRA_STREAM, uris)
        startActivity(Intent.createChooser(i.setType(job.mime.ifBlank { "*/*" }).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null))
    }

    /** From this phone, so also from the gallery and the music apps. */
    private fun delete(job: Job) {
        val left = mutableListOf<Uri>()
        job.files.map(Uri::parse).forEach { uri ->
            try {
                if (DocumentFile.isDocumentUri(this, uri)) DocumentFile.fromSingleUri(this, uri)?.delete()
                else if (contentResolver.delete(uri, null, null) == 0 && there(uri)) left += uri
            } catch (e: SecurityException) { left += uri }
        }
        if (left.isEmpty()) return Queue.remove(job.id)
        val sender = when {
            Build.VERSION.SDK_INT >= 30 -> MediaStore.createDeleteRequest(contentResolver, left).intentSender
            Build.VERSION.SDK_INT == 29 -> (runCatching { contentResolver.delete(left[0], null, null) }.exceptionOrNull() as? RecoverableSecurityException)?.userAction?.actionIntent?.intentSender
            else -> null
        }
        if (sender == null) return Toast.makeText(this, "It could not be deleted. Delete it in Files.", Toast.LENGTH_LONG).show()
        deleting = job
        confirm.launch(IntentSenderRequest.Builder(sender).build())
    }

    private fun there(uri: Uri) = runCatching { contentResolver.query(uri, arrayOf(MediaStore.MediaColumns._ID), null, null, null)?.use { it.count > 0 } ?: false }.getOrDefault(false)

    @OptIn(ExperimentalMaterial3Api::class)
    @Composable
    private fun Screen() {
        var text by remember { mutableStateOf("") }
        var choosing by remember { mutableStateOf<String?>(null) }
        var settings by remember { mutableStateOf(false) }
        var asked by remember { mutableStateOf<Job?>(null) }
        var query by remember { mutableStateOf("") }
        var now by remember { mutableLongStateOf(System.currentTimeMillis()) }
        LaunchedEffect(Unit) {
            while (true) {
                delay(5000)
                now = System.currentTimeMillis()
                if (lifecycle.currentState.isAtLeast(Lifecycle.State.STARTED) && Store.due(now).isNotEmpty()) Queue.start()
            }
        }
        fun look(raw: String) {
            val url = linkIn(raw) ?: raw.trim().takeIf { '.' in it && ' ' !in it }?.let { "https://$it" }
            if (url == null) Toast.makeText(this, "That is not a link", Toast.LENGTH_SHORT).show() else choosing = url
        }
        Scaffold(
            topBar = {
                TopAppBar(
                    title = { Text("One for All", style = MaterialTheme.typography.titleLarge) },
                    actions = {
                        IconButton({ settings = true }) { Icon(Icons.settings, "Settings", tint = MaterialTheme.colorScheme.onSurface) }
                    },
                )
            },
        ) { pad ->
            LazyColumn(Modifier.fillMaxSize().padding(pad).imePadding().wrapContentWidth().widthIn(max = 840.dp), contentPadding = PaddingValues(16.dp), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                item {
                    Row(Modifier.card(18).padding(end = 6.dp), verticalAlignment = Alignment.CenterVertically) {
                        val none = Color.Transparent
                        TextField(
                            text, { text = it }, Modifier.weight(1f), placeholder = { Text("Paste any link") }, singleLine = true,
                            colors = TextFieldDefaults.colors(focusedContainerColor = none, unfocusedContainerColor = none, focusedIndicatorColor = none, unfocusedIndicatorColor = none, cursorColor = MaterialTheme.colorScheme.secondary),
                            keyboardOptions = KeyboardOptions(keyboardType = KeyboardType.Uri, imeAction = ImeAction.Go), keyboardActions = KeyboardActions(onGo = { look(text) }),
                        )
                        Button(
                            onClick = {
                                if (text.isBlank()) {
                                    val clip = getSystemService(ClipboardManager::class.java).primaryClip?.getItemAt(0)?.coerceToText(this@MainActivity)?.toString().orEmpty()
                                    text = clip
                                    look(clip)
                                } else look(text)
                            },
                            modifier = Modifier.heightIn(min = 48.dp), shape = RoundedCornerShape(13.dp),
                        ) { Text(if (text.isBlank()) "Paste" else "Get", style = MaterialTheme.typography.titleMedium) }
                    }
                }
                item {
                    Row(
                        Modifier.fillMaxWidth().card().clickable { startActivity(Intent(this@MainActivity, ConvertActivity::class.java)) }.padding(12.dp),
                        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp),
                    ) {
                        Box(Modifier.size(42.dp).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) { Icon(Icons.convert, null, tint = MaterialTheme.colorScheme.secondary) }
                        Column(Modifier.weight(1f)) {
                            Text("Convert and edit", style = MaterialTheme.typography.titleMedium)
                            Text("Videos and sounds: MP3, smaller, GIF", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                        }
                        Icon(Icons.next, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
                Clip.offer?.let { url ->
                    item {
                        Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.secondaryContainer).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text("Copied: ${hostOf(url)}", Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis, color = MaterialTheme.colorScheme.onSecondaryContainer)
                            TextButton({ Clip.offer = null }) { Text("Hide", color = MaterialTheme.colorScheme.onSurfaceVariant) }
                            TextButton({ choosing = url; Clip.offer = null }) { Text("Download", color = MaterialTheme.colorScheme.secondary) }
                        }
                    }
                }
                Newer.offer?.let { (version, page) ->
                    item {
                        Row(Modifier.fillMaxWidth().card().padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text("Version $version is out", Modifier.weight(1f), maxLines = 1, overflow = TextOverflow.Ellipsis)
                            TextButton({ Newer.later(this@MainActivity) }) { Text("Later", color = MaterialTheme.colorScheme.onSurfaceVariant) }
                            TextButton({ runCatching { startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(page))) } }) { Text("Get it", color = MaterialTheme.colorScheme.secondary) }
                        }
                    }
                }
                if (Queue.paused || Store.jobs.any { it.active }) item {
                    Row(verticalAlignment = Alignment.CenterVertically) {
                        Text(if (Queue.paused) "Everything is paused" else if (Queue.offline) "No connection, ${Store.jobs.count { it.active }} waiting" else "${Store.jobs.count { it.active }} in the queue", Modifier.weight(1f), color = MaterialTheme.colorScheme.onSurfaceVariant)
                        TextButton({ Queue.pause(!Queue.paused) }) { Text(if (Queue.paused) "Continue all" else "Pause all", color = MaterialTheme.colorScheme.onSurface) }
                    }
                }
                if (Store.jobs.isEmpty()) item { Welcome() }
                if (Store.jobs.size > 4) item {
                    OutlinedTextField(
                        query, { query = it }, Modifier.fillMaxWidth(), placeholder = { Text("Search your downloads") }, singleLine = true,
                        leadingIcon = { Icon(Icons.search, null) }, shape = RoundedCornerShape(14.dp),
                        trailingIcon = { if (query.isNotEmpty()) IconButton({ query = "" }) { Icon(Icons.close, "Clear the search") } },
                        colors = OutlinedTextFieldDefaults.colors(focusedBorderColor = MaterialTheme.colorScheme.secondary, cursorColor = MaterialTheme.colorScheme.secondary),
                    )
                }
                val shown = if (query.isBlank()) Store.jobs else Store.jobs.filter { it.title.contains(query.trim(), ignoreCase = true) || it.url.contains(query.trim(), ignoreCase = true) }
                if (query.isNotBlank() && shown.isEmpty()) item { Text("Nothing matches “${query.trim()}”.", Modifier.padding(8.dp), color = MaterialTheme.colorScheme.onSurfaceVariant) }
                val going = shown.filter { it.active || it.state == State.Paused }
                val rest = shown.filter { !it.active && it.state != State.Paused }
                if (going.isNotEmpty()) item(key = "going") { Heading("In progress", going.size) }
                items(going, key = { it.id }) { job -> Item(job, now) { asked = job } }
                if (rest.isNotEmpty()) item(key = "rest") { Heading("Saved", rest.size) }
                items(rest, key = { it.id }) { job -> Item(job, now) { asked = job } }
            }
        }
        choosing?.let { url ->
            ModalBottomSheet(onDismissRequest = { choosing = null }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) {
                Ask(url, "") { start(it); choosing = null; text = "" }
            }
        }
        if (settings) ModalBottomSheet(onDismissRequest = { settings = false }, sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true)) { SettingsSheet() }
        asked?.let { job ->
            AlertDialog(
                onDismissRequest = { asked = null }, title = { Text("Delete this?") },
                text = { Text(if (job.files.isEmpty()) "It is taken off the list." else "Delete it from this phone, so also from the gallery, or only take it off the list?") },
                confirmButton = { TextButton(onClick = { Queue.remove(job.id); asked = null }) { Text("Only the list", color = MaterialTheme.colorScheme.onSurface) } },
                dismissButton = if (job.files.isEmpty()) null else ({ TextButton(onClick = { delete(job); asked = null }) { Text("Delete from phone", color = MaterialTheme.colorScheme.error) } }),
            )
        }
    }

    @Composable
    private fun Item(job: Job, now: Long, remove: () -> Unit) {
        val planned = job.state == State.Waiting && job.start > now
        Column(
            Modifier.fillMaxWidth().card()
                .clickable(enabled = job.state == State.Done && job.files.isNotEmpty(), onClickLabel = "Open") { open(job) }.padding(start = 12.dp, top = 12.dp, bottom = 12.dp, end = 4.dp),
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            val kept = if (job.kept > 0) " ${bytes(this@MainActivity, job.kept)} kept." else ""
            val info = when (job.state) {
                State.Waiting -> when {
                    planned && job.error.isNotBlank() -> "${if (job.error == BUSY) "The site is busy." else "Connection lost."}$kept Tries again ${whenText(job.start, now)}"
                    planned && job.total > 0 -> "${job.files.size} of ${job.total} saved, next ${whenText(job.start, now)}"
                    planned -> "Starts ${whenText(job.start, now)}"
                    Queue.paused -> "Paused"
                    job.recipe == null && Queue.offline -> "No connection.$kept It goes on when the connection is back."
                    job.recipe == null && Queue.noWifi -> "Waiting for Wi-Fi" + if (kept.isEmpty()) "" else ".$kept"
                    else -> "Waiting" + if (kept.isEmpty()) "" else ".$kept"
                }
                State.Running -> job.line.ifBlank { "Starting" }
                State.Done -> (if (job.detail.isNotBlank() && job.files.size == 1) listOf(if (job.kind == Kind.File) plainKind(job) else job.detail) else listOf(job.label, if (job.files.isEmpty()) "nothing new" else if (job.files.size > 1) "${job.files.size} files" else "Saved")).plus(if (job.lost > 0) listOf("${job.lost} did not work") else emptyList()).joinToString(", ")
                State.Failed -> job.error + if (job.kept > 0) "$kept Try again goes on from there." else ""
                State.Canceled -> "Stopped"
                State.Paused -> if (job.percent > 0) "Paused at ${job.percent.toInt()} %.$kept" else "Paused"
            }
            Row(verticalAlignment = Alignment.CenterVertically) {
                Thumbnail(job.files.firstOrNull().takeIf { job.state == State.Done }, job.kind.audio, job.thumb.takeIf { it.isNotBlank() && job.state != State.Done }, if (job.kind != Kind.File) null else (job.detail.substringBefore(" · ").takeIf { it.isNotBlank() && it.length <= 5 } ?: Safety.ext(job.title)).lowercase())
                Column(Modifier.weight(1f).padding(horizontal = 12.dp)) {
                    Text(job.title.ifBlank { job.url }, maxLines = 2, overflow = TextOverflow.Ellipsis, style = MaterialTheme.typography.titleSmall)
                    Text(info, color = if (job.state == State.Failed) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                    if (job.state == State.Done || job.state == State.Failed) job.safety?.let { SafetyLine(it) }
                }
                when {
                    job.state == State.Done -> if (job.files.isNotEmpty()) Tool(Icons.share, "Share") { share(job) }
                    job.state == State.Paused -> Tool(Icons.play, "Continue") { Queue.resume(job.id) }
                    job.active -> {
                        if (job.state == State.Running) Tool(Icons.pause, "Pause") { Queue.hold(job.id) }
                        if (planned) Tool(Icons.play, "Start now") { Queue.startNow(job.id) }
                        else if (job.state == State.Waiting && Store.due(now).firstOrNull()?.id != job.id) Tool(Icons.up, "Move to front") { Queue.front(job.id) }
                        Tool(Icons.close, "Stop") { Queue.cancel(job.id) }
                    }
                    else -> Tool(Icons.retry, "Try again") { Queue.again(job.id) }
                }
                if (!job.active) Tool(Icons.trash, "Delete", remove)
            }
            if (job.state == State.Failed && job.safety?.level == Level.Danger && !job.risky) {
                // The person decides; nothing is fetched again.
                OutlinedButton({ Queue.keepAnyway(job.id) }, Modifier.heightIn(min = 44.dp)) { Text("Save anyway", color = MaterialTheme.colorScheme.error) }
            }
            if ((job.state == State.Paused || job.state == State.Waiting && job.kept > 0) && job.percent > 0) LinearProgressIndicator({ job.percent / 100f }, Modifier.fillMaxWidth().padding(end = 8.dp), color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (job.state == State.Running) {
                val m = Modifier.fillMaxWidth().padding(end = 8.dp)
                if (job.percent > 0) LinearProgressIndicator({ job.percent / 100f }, m, color = MaterialTheme.colorScheme.secondary) else LinearProgressIndicator(m, color = MaterialTheme.colorScheme.secondary)
            }
        }
    }

    @Composable
    private fun Heading(name: String, count: Int) = Row(Modifier.padding(start = 4.dp, top = 8.dp), verticalAlignment = Alignment.Bottom) {
        Text(name, style = MaterialTheme.typography.titleMedium)
        Text("  $count", style = MaterialTheme.typography.titleSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    }

    @Composable
    private fun Tool(icon: ImageVector, name: String, act: () -> Unit) = IconButton(act, Modifier.size(48.dp)) { Icon(icon, name, tint = MaterialTheme.colorScheme.onSurfaceVariant) }

    @Composable
    private fun SettingsSheet() {
        val s = remember { Settings(this) }
        var usual by remember { mutableStateOf(s.usual) }
        var wifi by remember { mutableStateOf(s.wifiOnly) }
        var direct by remember { mutableStateOf(s.direct) }
        Column(Modifier.verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 24.dp).navigationBarsPadding(), verticalArrangement = Arrangement.spacedBy(16.dp)) {
            Text("Settings", style = MaterialTheme.typography.titleLarge, color = MaterialTheme.colorScheme.onSurface)
            Text("Usual quality", style = MaterialTheme.typography.titleMedium)
            Row3(Kind.entries.filter { it.choosable }, usual) { usual = it; s.usual = it }
            Text("Save in", style = MaterialTheme.typography.titleMedium)
            Row(
                Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(MaterialTheme.colorScheme.background).clickable { pickFolder.launch(folder) }.padding(16.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(folder?.let { DocumentFile.fromTreeUri(this@MainActivity, it)?.name } ?: "Movies and Music, One for All", Modifier.weight(1f))
                Text("Change", color = MaterialTheme.colorScheme.secondary, style = MaterialTheme.typography.titleSmall)
            }
            if (folder != null) TextButton({ s.folder = null; folder = null }) { Text("Use the usual folder", color = MaterialTheme.colorScheme.onSurface) }
            Choice("Start at once when I share", "Uses the usual quality, without asking.", direct) { direct = it; s.direct = it }
            Choice("Only on Wi-Fi", "Waits until there is one, then starts by itself.", wifi) { wifi = it; s.wifiOnly = it; Queue.changed() }
            var policy by remember { mutableStateOf(false) }
            Row(Modifier.fillMaxWidth().clickable { policy = !policy }.padding(vertical = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                Column(Modifier.weight(1f)) {
                    Text("Privacy policy", style = MaterialTheme.typography.titleMedium)
                    Text("No accounts, no ads, no tracking. What you save stays on this phone.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
                Icon(Icons.next, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (policy) Policy()
        }
    }

    /** The policy that comes with the app, readable without a connection. */
    @Composable
    private fun Policy() {
        val text = remember { resources.openRawResource(R.raw.privacy).bufferedReader().use { it.readText() } }
        Column(verticalArrangement = Arrangement.spacedBy(10.dp)) {
            text.split(Regex("\n{2,}")).map { it.trim() }.filter { it.isNotEmpty() && !it.startsWith("# ") }.forEach { block ->
                when {
                    block.startsWith("## ") -> Text(block.removePrefix("## "), Modifier.padding(top = 8.dp), style = MaterialTheme.typography.titleMedium)
                    block.startsWith("- ") -> block.split(Regex("\n(?=- )")).forEach { Text("•  " + plain(it.removePrefix("- ")), style = MaterialTheme.typography.bodyMedium) }
                    else -> Text(plain(block), style = MaterialTheme.typography.bodyMedium)
                }
            }
        }
    }

    private fun plain(s: String) = s.replace("**", "").replace(Regex("\\s*\n\\s*"), " ")
}

/** The first screen, before anything was downloaded: what a link can bring, in four cards. */
@Composable
private fun Welcome() {
    val cards = listOf(
        Triple(Icons.media, "Videos and music", "From almost any site, in the quality you pick."),
        Triple(Icons.file, "Any file", "ZIP, RAR, PDF, apps, games: whatever the link leads to."),
        Triple(Icons.shield, "Checked first", "Every file is looked at before it is kept. A dangerous one waits for you."),
        Triple(Icons.pause, "Pause and go on", "What arrived is kept, even when the connection drops."),
    )
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        BoxWithConstraints {
            val columns = if (maxWidth >= 600.dp) 4 else 2
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                cards.chunked(columns).forEach { row ->
                    Row(Modifier.fillMaxWidth().height(IntrinsicSize.Max), horizontalArrangement = Arrangement.spacedBy(12.dp)) {
                        row.forEach { (icon, title, text) ->
                            Column(Modifier.weight(1f).fillMaxHeight().card().padding(16.dp).semantics(mergeDescendants = true) {}, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                                Box(Modifier.size(44.dp).clip(RoundedCornerShape(12.dp)).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
                                    Icon(icon, null, tint = MaterialTheme.colorScheme.secondary)
                                }
                                Text(title, style = MaterialTheme.typography.titleMedium)
                                Text(text, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
                            }
                        }
                    }
                }
            }
        }
        Row(Modifier.padding(horizontal = 4.dp), verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            Icon(Icons.share, null, Modifier.size(18.dp), tint = MaterialTheme.colorScheme.onSurfaceVariant)
            Text("Or share a link to One for All from any app.", style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
}

/** The badge already shows a file's ending, so its line says what kind of file it is: "Archive · 11 MB". */
private fun plainKind(job: Job): String {
    val parts = job.detail.split(" · ")
    val ext = parts.first()
    return if (ext.length <= 5 && ext.none { it.isWhitespace() }) (listOf(Safety.kind(".$ext")) + parts.drop(1)).joinToString(" · ") else job.detail
}
