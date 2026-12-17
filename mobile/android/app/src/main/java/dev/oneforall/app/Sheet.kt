package dev.oneforall.app

import android.text.format.DateFormat
import android.view.WindowManager
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.draw.clip
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import androidx.compose.foundation.layout.*
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.DialogWindowProvider

/**
 * What comes up for a link: the video with every quality it really has and the size
 * each comes to, or a playlist to tick videos in. Picking and pressing Download starts it.
 */
@Composable
fun Ask(url: String, title: String, pick: (List<Job>) -> Unit) {
    val c = LocalContext.current
    val usual = remember { Settings(c).usual }
    var listing by remember { mutableStateOf(isPlaylist(url)) }
    var look by remember { mutableStateOf<Look?>(null) }
    var failed by remember { mutableStateOf<String?>(null) }
    val id = remember(url, listing) { "look-${url.hashCode()}-$listing" }
    LaunchedEffect(url, listing) {
        look = null; failed = null
        runCatching { withContext(Dispatchers.IO) { Lookup.look(c, url, listing, id) } }.onSuccess { look = it }.onFailure { failed = explain(it.message.orEmpty()) }
    }
    DisposableEffect(id) { onDispose { Lookup.stop(id) } }
    val l = look
    when {
        failed != null -> Failed(failed!!, usual) { kind, start -> pick(listOf(Job(url = url, kind = kind, title = title, start = start))) }
        l == null -> Box(Modifier.fillMaxWidth().heightIn(min = 280.dp).navigationBarsPadding(), contentAlignment = Alignment.Center) {
            Column(horizontalAlignment = Alignment.CenterHorizontally, verticalArrangement = Arrangement.spacedBy(12.dp)) {
                CircularProgressIndicator(color = MaterialTheme.colorScheme.secondary)
                Text("Looking at the link", style = MaterialTheme.typography.titleMedium)
                Text(hostOf(url), color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
        }
        l.file != null -> FileCard(l.file, pick)
        l.list -> Playlist(l, usual, pick)
        else -> Video(url, l, usual, onList = { listing = true }, pick)
    }
}

/** A link to a file: what it is, how big, and what its name already tells. */
@Composable
private fun FileCard(r: Remote, pick: (List<Job>) -> Unit) {
    val c = LocalContext.current
    val before = remember(r) { Safety.byName(r.name, r.https) }
    var start by remember { mutableLongStateOf(0L) }
    Column(Modifier.fillMaxWidth().navigationBarsPadding()) {
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(14.dp)) {
                Box(Modifier.size(56.dp).clip(RoundedCornerShape(14.dp)).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
                    Text(Safety.ext(r.name).uppercase().take(4).ifBlank { "FILE" }, style = MaterialTheme.typography.labelLarge)
                }
                Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(r.name, style = MaterialTheme.typography.titleMedium, maxLines = 3, overflow = TextOverflow.Ellipsis)
                    Text(listOfNotNull(r.size?.let { bytes(c, it) }, hostOf(r.url), if (r.ranges) "can be paused" else "cannot be paused").joinToString(" · "), color = MaterialTheme.colorScheme.onSurfaceVariant, style = MaterialTheme.typography.bodySmall)
                }
            }
            SafetyLine(before, before = true)
            Text("It is checked again once it has arrived.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            When(start) { start = it }
            Spacer(Modifier.height(4.dp))
        }
        Go("Download", r.size?.let { bytes(c, it) }) { pick(listOf(Job(url = r.url, kind = Kind.File, title = r.name, start = start))) }
    }
}

/** Whether a file looks safe, in its colour; a tap shows why, and its fingerprint. */
@Composable
fun SafetyLine(s: Safety, before: Boolean = false) {
    val c = LocalContext.current
    var open by remember { mutableStateOf(false) }
    val colour = when (s.level) { Level.Danger -> MaterialTheme.colorScheme.error; Level.Careful -> androidx.compose.ui.graphics.Color(0xFFB26A00); Level.Safe -> MaterialTheme.colorScheme.onSurfaceVariant }
    val head = when (s.level) { Level.Danger -> "Dangerous"; Level.Careful -> "Be careful"; Level.Safe -> if (before) "Nothing suspicious in its name" else "Looks safe" }
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).clickable(onClickLabel = "Why") { open = !open }.padding(vertical = 4.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
            Icon(Icons.shield, null, Modifier.size(16.dp), tint = colour)
            // In the list the verdict is enough: why is a tap away.
            Text(head + (s.reasons.firstOrNull()?.takeIf { s.level != Level.Safe && (open || before) }?.let { ": $it" } ?: ""), color = colour, style = MaterialTheme.typography.bodySmall, fontWeight = FontWeight.Medium, maxLines = if (open) 6 else 2, overflow = TextOverflow.Ellipsis)
            if (!open && !before) Text("›", color = colour, style = MaterialTheme.typography.bodySmall)
        }
        if (open) {
            s.reasons.drop(if (s.level == Level.Safe) 0 else 1).forEach { Text("· $it", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
            if (s.kind.isNotBlank()) Text("The content is: ${s.kind}", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            if (s.sha256.isNotBlank()) {
                Text("SHA-256 ${s.sha256}", style = MaterialTheme.typography.labelSmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
                // Only the fingerprint goes to VirusTotal, and only on this tap.
                TextButton({ runCatching { c.startActivity(android.content.Intent(android.content.Intent.ACTION_VIEW, android.net.Uri.parse("https://www.virustotal.com/gui/file/${s.sha256}"))) } }, contentPadding = PaddingValues(0.dp)) {
                    Text("Look it up on VirusTotal", color = MaterialTheme.colorScheme.secondary)
                }
            }
        }
    }
}

/** Playlist pages, as opposed to a video that comes with one. */
fun isPlaylist(url: String) = maybeList(url) && "/watch" !in url && "youtu.be/" !in url

@Composable
private fun Failed(why: String, usual: Kind, pick: (Kind, Long) -> Unit) {
    var start by remember { mutableLongStateOf(0L) }
    Column(Modifier.fillMaxWidth().verticalScroll(rememberScrollState()).padding(horizontal = 20.dp).padding(bottom = 20.dp).navigationBarsPadding(), verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Text("Download", style = MaterialTheme.typography.titleLarge)
        Text(why, color = MaterialTheme.colorScheme.onSurfaceVariant)
        Text("You can still try one of these.", style = MaterialTheme.typography.titleMedium)
        When(start) { start = it }
        Row3(Kind.entries.filter { it.choosable }, usual) { pick(it, start) }
    }
}

@Composable
private fun Video(url: String, l: Look, usual: Kind, onList: () -> Unit, pick: (List<Job>) -> Unit) {
    val c = LocalContext.current
    var sound by remember { mutableStateOf(usual.audio) }
    var format by remember { mutableStateOf(if (usual.audio) usual else Kind.Mp3) }
    val want = when (usual) { Kind.P720 -> 720; Kind.P480 -> 480; Kind.Max -> Int.MAX_VALUE; else -> 1080 }
    var height by remember { mutableIntStateOf((l.qualities.firstOrNull { it.height <= want } ?: l.qualities.lastOrNull())?.height ?: 0) }
    var start by remember { mutableLongStateOf(0L) }
    var always by remember { mutableStateOf(false) }
    val mp3 = l.duration?.let { (it * 190 * 125).toLong() }
    val size = if (sound) (if (format == Kind.M4a) l.audio else mp3) else l.qualities.firstOrNull { it.height == height }?.size
    Column(Modifier.fillMaxWidth().navigationBarsPadding()) {
        Column(Modifier.weight(1f, fill = false).verticalScroll(rememberScrollState()).padding(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(14.dp)) {
            Box(Modifier.fillMaxWidth().aspectRatio(16 / 9f).clip(RoundedCornerShape(14.dp))) {
                Remote(l.thumb, Modifier.fillMaxSize())
                l.duration?.takeIf { it > 0 }?.let { Badge(length(it), Modifier.align(Alignment.BottomEnd).padding(8.dp)) }
            }
            Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                Text(l.title, style = MaterialTheme.typography.titleMedium, maxLines = 3, overflow = TextOverflow.Ellipsis)
                if (l.uploader.isNotBlank()) Text(l.uploader, color = MaterialTheme.colorScheme.onSurfaceVariant)
            }
            if (maybeList(url)) OutlinedButton(onList, Modifier.fillMaxWidth().heightIn(min = 48.dp), shape = RoundedCornerShape(12.dp)) { Text("Part of a playlist. Show all its videos", color = MaterialTheme.colorScheme.secondary) }
            Segments(listOf("Video", "Only sound"), if (sound) 1 else 0) { sound = it == 1 }
            if (sound) {
                Option("MP3", "Plays everywhere", mp3, about = true, on = format == Kind.Mp3) { format = Kind.Mp3 }
                Option("M4A", "As the site has it, nothing lost again", l.audio, on = format == Kind.M4a) { format = Kind.M4a }
            } else if (l.qualities.isEmpty()) {
                Text("The site does not say which qualities it has. The best one up to 1080p is saved.", color = MaterialTheme.colorScheme.onSurfaceVariant)
            } else l.qualities.forEach { q ->
                val label = if (q.height >= 2160) "4K" else if (q.height >= 1440) "2K" else "${q.height}p"
                val note = listOfNotNull(if (q.height >= 1440) "${q.height}p" else if (q.height >= 720) "HD" else if (q.height >= 480) "SD" else "Small", if (q.fps > 30) "${q.fps} fps" else null, q.codec.takeIf { it != "H.264" }).joinToString(" · ")
                Option(label, note, q.size, about = !q.exact, on = height == q.height) { height = q.height }
            }
            if (!sound && !Engine.ffmpegRuns && l.qualities.isNotEmpty()) Text("This phone joins picture and sound itself, which works for H.264 only.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            When(start) { start = it }
            if (l.saved) Text("You saved this one before.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
            Choice("Always like this, without asking", "Sharing then starts at once in this quality. You can turn it off in Settings.", always) { always = it }
            Spacer(Modifier.height(4.dp))
        }
        val about = if (sound) format == Kind.Mp3 else l.qualities.firstOrNull { it.height == height }?.exact == false
        Go("Download", size?.let { (if (about) "about " else "") + bytes(c, it) }) {
            if (always) Settings(c).let { it.usual = if (sound) format else kindFor(height); it.direct = true }
            pick(listOf(Job(url = url, kind = if (sound) format else Kind.Best, title = l.title, start = start, height = if (sound) 0 else height, thumb = l.thumb.orEmpty())))
        }
    }
}

/** The usual quality nearest to a height picked from what one video has. */
fun kindFor(height: Int) = when { height <= 0 -> Kind.Best; height <= 480 -> Kind.P480; height <= 720 -> Kind.P720; height <= 1080 -> Kind.Best; else -> Kind.Max }

@Composable
private fun Playlist(l: Look, usual: Kind, pick: (List<Job>) -> Unit) {
    val picks = remember { mutableStateMapOf<String, Boolean>().apply { l.entries.forEach { put(it.url, !it.saved) } } }
    val options = buildList { if (Engine.ffmpegRuns) add("Up to 4K" to 2160); add("Up to 1080p" to 1080); add("Up to 720p" to 720); add("Up to 480p" to 480); add("MP3" to -1); add("M4A" to -2) }
    var quality by remember { mutableIntStateOf(when (usual) { Kind.Mp3 -> -1; Kind.M4a -> -2; Kind.P720 -> 720; Kind.P480 -> 480; else -> 1080 }) }
    var start by remember { mutableLongStateOf(0L) }
    var every by remember { mutableStateOf(Every.Once) }
    val chosen = l.entries.filter { picks[it.url] == true }
    val all = chosen.size == l.entries.size
    Column(Modifier.fillMaxWidth().navigationBarsPadding()) {
        androidx.compose.foundation.lazy.LazyColumn(Modifier.weight(1f, fill = false), contentPadding = PaddingValues(horizontal = 20.dp), verticalArrangement = Arrangement.spacedBy(10.dp)) {
            item {
                Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
                    Text(l.title.ifBlank { "Playlist" }, style = MaterialTheme.typography.titleLarge, maxLines = 3, overflow = TextOverflow.Ellipsis)
                    Text(listOf(l.uploader, "${l.entries.size} videos").filter { it.isNotBlank() }.joinToString(" · "), color = MaterialTheme.colorScheme.onSurfaceVariant)
                }
            }
            item {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    Text("${chosen.size} of ${l.entries.size} chosen", Modifier.weight(1f), style = MaterialTheme.typography.titleSmall)
                    TextButton({ l.entries.forEach { picks[it.url] = !all } }) { Text(if (all) "Choose none" else "Choose all", color = MaterialTheme.colorScheme.secondary) }
                }
            }
            item { Chips("Quality", options.map { (n, v) -> n to (v == quality) }) { quality = options[it].second } }
            item { When(start) { start = it } }
            item { Chips("One every", Every.entries.map { it.label to (it == every) }) { every = Every.entries[it] } }
            items(l.entries.size, key = { l.entries[it].url }) { i ->
                val e = l.entries[i]
                val on = picks[e.url] == true
                Row(
                    Modifier.fillMaxWidth().card(14).toggleable(on, role = Role.Checkbox) { picks[e.url] = it }.padding(8.dp),
                    verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
                ) {
                    Checkbox(on, null, colors = CheckboxDefaults.colors(checkedColor = MaterialTheme.colorScheme.secondary))
                    Box(Modifier.size(112.dp, 63.dp).clip(RoundedCornerShape(9.dp))) {
                        Remote(e.thumb, Modifier.fillMaxSize())
                        e.duration?.takeIf { it > 0 }?.let { Badge(length(it), Modifier.align(Alignment.BottomEnd).padding(4.dp)) }
                    }
                    Column(Modifier.weight(1f), verticalArrangement = Arrangement.spacedBy(2.dp)) {
                        Text(e.title.ifBlank { e.url }, style = MaterialTheme.typography.bodyMedium, maxLines = 2, overflow = TextOverflow.Ellipsis)
                        Text(if (e.saved) "${i + 1} · Saved before" else "${i + 1}", style = MaterialTheme.typography.bodySmall, color = if (e.saved) MaterialTheme.colorScheme.secondary else MaterialTheme.colorScheme.onSurfaceVariant)
                    }
                }
            }
            if (l.entries.size >= 500) item { Text("Showing the first 500 videos.", style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant) }
        }
        Go(if (chosen.size == 1) "Download 1 video" else "Download ${chosen.size} videos", null, enabled = chosen.isNotEmpty()) {
            val first = if (start > 0) start else System.currentTimeMillis()
            val kind = when (quality) { -1 -> Kind.Mp3; -2 -> Kind.M4a; else -> Kind.Best }
            pick(chosen.mapIndexed { i, e ->
                val at = if (every.gap > 0 || start > 0) first + i * every.gap else 0L
                Job(url = e.url, kind = kind, title = e.title, start = at, height = quality.coerceAtLeast(0), thumb = e.thumb.orEmpty(), rank = System.currentTimeMillis() + i)
            })
        }
    }
}

@Composable
private fun Option(title: String, note: String, size: Long?, about: Boolean = false, on: Boolean, pick: () -> Unit) {
    val c = LocalContext.current
    val s = MaterialTheme.colorScheme
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(if (on) s.secondaryContainer else s.surfaceVariant)
            .border(if (on) 1.5.dp else 1.dp, if (on) s.secondary else s.outlineVariant, RoundedCornerShape(14.dp))
            .selectable(on, role = Role.RadioButton, onClick = pick).heightIn(min = 60.dp).padding(horizontal = 12.dp),
        verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(10.dp),
    ) {
        RadioButton(on, null, colors = RadioButtonDefaults.colors(selectedColor = s.secondary))
        Column(Modifier.weight(1f)) {
            Text(title, style = MaterialTheme.typography.titleMedium)
            if (note.isNotBlank()) Text(note, style = MaterialTheme.typography.bodySmall, color = s.onSurfaceVariant)
        }
        size?.let { Text((if (about) "about " else "") + bytes(c, it), style = MaterialTheme.typography.bodyMedium, color = if (on) s.onSurface else s.onSurfaceVariant) }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Segments(names: List<String>, on: Int, pick: (Int) -> Unit) {
    SingleChoiceSegmentedButtonRow(Modifier.fillMaxWidth()) {
        names.forEachIndexed { i, n ->
            SegmentedButton(i == on, { pick(i) }, SegmentedButtonDefaults.itemShape(i, names.size),
                colors = SegmentedButtonDefaults.colors(activeContainerColor = MaterialTheme.colorScheme.secondaryContainer, activeContentColor = MaterialTheme.colorScheme.onSurface)) { Text(n) }
        }
    }
}

@Composable
private fun Badge(text: String, modifier: Modifier) =
    Text(text, modifier.clip(RoundedCornerShape(4.dp)).background(androidx.compose.ui.graphics.Color.Black.copy(alpha = 0.7f)).padding(horizontal = 5.dp, vertical = 1.dp),
        color = androidx.compose.ui.graphics.Color.White, style = MaterialTheme.typography.labelSmall)

/** The one button that matters, in reach of the thumb. */
@Composable
private fun Go(title: String, detail: String?, enabled: Boolean = true, act: () -> Unit) {
    Button(act, Modifier.fillMaxWidth().padding(horizontal = 20.dp, vertical = 12.dp).heightIn(min = 56.dp), enabled = enabled, shape = RoundedCornerShape(16.dp)) {
        Icon(Icons.down, null, Modifier.size(20.dp))
        Spacer(Modifier.width(8.dp))
        Text(title, style = MaterialTheme.typography.titleMedium)
        detail?.let { Spacer(Modifier.width(8.dp)); Text(it, style = MaterialTheme.typography.bodyMedium) }
    }
}

/** Now, or at a time of one's own. */
@Composable
private fun When(start: Long, set: (Long) -> Unit) {
    var which by remember { mutableIntStateOf(0) }
    var picking by remember { mutableStateOf(false) }
    val now = remember(start) { System.currentTimeMillis() }
    val labels = listOf("Now", "In 1 hour", "Tonight (01:00)", if (which == 3) whenText(start, now) else "Pick date and time")
    Chips("When", labels.mapIndexed { i, label -> label to (i == which) }) { i ->
        if (i == 3) { picking = true; return@Chips }
        which = i
        val t = System.currentTimeMillis()
        set(when (i) { 1 -> t + HOUR; 2 -> nextAt(1, 0, t); else -> 0 })
    }
    if (picking) Moment({ picking = false }) { picking = false; which = 3; set(it) }
}

/** The sheet has the colour of a dialog, so what is behind one is darkened. */
@Composable
private fun Dim() {
    val window = (LocalView.current.parent as? DialogWindowProvider)?.window
    SideEffect { window?.addFlags(WindowManager.LayoutParams.FLAG_DIM_BEHIND); window?.setDimAmount(0.6f) }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Moment(close: () -> Unit, pick: (Long) -> Unit) {
    val c = LocalContext.current
    val soon = remember { java.util.Calendar.getInstance().apply { add(java.util.Calendar.HOUR_OF_DAY, 1) } }
    val today = remember { System.currentTimeMillis().let { it + java.util.TimeZone.getDefault().getOffset(it) }.let { it - it % (24 * HOUR) } }
    val first = remember { soon.timeInMillis.let { it + java.util.TimeZone.getDefault().getOffset(it) }.let { it - it % (24 * HOUR) } }
    val day = rememberDatePickerState(initialSelectedDateMillis = first, selectableDates = object : SelectableDates {
        override fun isSelectableDate(utcTimeMillis: Long) = utcTimeMillis >= today
    })
    val time = rememberTimePickerState(soon.get(java.util.Calendar.HOUR_OF_DAY), soon.get(java.util.Calendar.MINUTE), DateFormat.is24HourFormat(c))
    var clock by remember { mutableStateOf(false) }
    val s = MaterialTheme.colorScheme
    val text = ButtonDefaults.textButtonColors(contentColor = s.onSurface)
    val days = DatePickerDefaults.colors(todayContentColor = s.onSurface, todayDateBorderColor = s.secondary, dayContentColor = s.onSurface)
    if (!clock) DatePickerDialog(
        close, { TextButton({ if (day.selectedDateMillis != null) clock = true }, colors = text) { Text("Next") } },
        dismissButton = { TextButton(close, colors = text) { Text("Cancel") } }, colors = days,
    ) { Dim(); DatePicker(day, title = { Text("Start on", Modifier.padding(start = 24.dp, top = 16.dp)) }, showModeToggle = false, colors = days) }
    else {
        val at = day.selectedDateMillis?.let { startOf(it, time.hour, time.minute) } ?: 0
        val past = at <= System.currentTimeMillis()
        AlertDialog(
            close, { TextButton({ if (!past) pick(at) }, enabled = !past, colors = text) { Text("Set") } },
            dismissButton = { TextButton({ clock = false }, colors = text) { Text("Back") } },
            text = {
                Dim()
                Column(Modifier.verticalScroll(rememberScrollState()), horizontalAlignment = Alignment.CenterHorizontally) {
                    TimePicker(
                        time, colors = TimePickerDefaults.colors(
                            clockDialColor = s.background, timeSelectorSelectedContainerColor = s.primary, timeSelectorSelectedContentColor = s.onPrimary,
                            timeSelectorUnselectedContainerColor = s.background, periodSelectorSelectedContainerColor = s.primary, periodSelectorSelectedContentColor = s.onPrimary,
                        ),
                    )
                    if (past) Text("That time is over already.", color = s.error)
                }
            },
        )
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Chips(title: String, all: List<Pair<String, Boolean>>, pick: (Int) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(2.dp)) {
        Text(title, style = MaterialTheme.typography.titleMedium, color = MaterialTheme.colorScheme.onSurface)
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            all.forEachIndexed { i, (label, on) ->
                FilterChip(
                    on, { pick(i) }, { Text(label) },
                    colors = FilterChipDefaults.filterChipColors(labelColor = MaterialTheme.colorScheme.onSurface, selectedContainerColor = MaterialTheme.colorScheme.secondary, selectedLabelColor = MaterialTheme.colorScheme.onSecondary),
                    border = FilterChipDefaults.filterChipBorder(true, on, borderColor = MaterialTheme.colorScheme.outline),
                )
            }
        }
    }
}

@Composable
fun Choice(title: String, note: String, on: Boolean, set: (Boolean) -> Unit) {
    Row(Modifier.fillMaxWidth().toggleable(on, role = Role.Switch, onValueChange = set), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(end = 12.dp)) {
            Text(title, color = MaterialTheme.colorScheme.onSurface)
            Text(note, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
        Switch(checked = on, onCheckedChange = null)
    }
}

@Composable
fun Row3(kinds: List<Kind>, usual: Kind, pick: (Kind) -> Unit) = Tiles(kinds, { it.label to it.note }, { it == usual }, pick)

@OptIn(ExperimentalLayoutApi::class)
@Composable
fun <T> Tiles(all: List<T>, words: (T) -> Pair<String, String>, main: (T) -> Boolean, pick: (T) -> Unit) {
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp), maxItemsInEachRow = 2) {
        all.forEach { k ->
            OutlinedButton(
                onClick = { pick(k) }, modifier = Modifier.weight(1f).heightIn(min = 60.dp), shape = MaterialTheme.shapes.medium,
                border = BorderStroke(1.5.dp, if (main(k)) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline),
                colors = if (main(k)) ButtonDefaults.outlinedButtonColors(containerColor = MaterialTheme.colorScheme.primary, contentColor = MaterialTheme.colorScheme.onPrimary)
                else ButtonDefaults.outlinedButtonColors(contentColor = MaterialTheme.colorScheme.onSurface),
            ) {
                Column(Modifier.fillMaxWidth()) {
                    Text(words(k).first, style = MaterialTheme.typography.titleMedium)
                    Text(words(k).second, style = MaterialTheme.typography.bodySmall)
                }
            }
        }
    }
}
