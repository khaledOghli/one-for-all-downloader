package dev.oneforall.app

import android.content.Context
import android.graphics.Bitmap
import android.media.MediaMetadataRetriever
import android.net.Uri
import android.os.Build
import android.util.Size
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The same drawings as on the desktop. */
object Icons {
    private fun of(path: String) = ImageVector.Builder(defaultWidth = 24.dp, defaultHeight = 24.dp, viewportWidth = 24f, viewportHeight = 24f)
        .addPath(addPathNodes(path), stroke = SolidColor(Color.Black), strokeLineWidth = 1.75f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round).build()

    val down by lazy { of("M12 4v11m-5-4.5 5 5 5-5M5 20h14") }
    val settings by lazy { of("M4 7h9m5 0h2M4 17h2m5 0h9M15 4.5v5M8 14.5v5") }
    val convert by lazy { of("M4 8h13m-4-4 4 4-4 4M20 16H7m4-4-4 4 4 4") }
    val share by lazy { of("M12 15V4m-4 3.5 4-4 4 4M6 11v8a1 1 0 0 0 1 1h10a1 1 0 0 0 1-1v-8") }
    val close by lazy { of("M6 6l12 12M18 6 6 18") }
    val trash by lazy { of("M5 7h14M10 7V4.5h4V7M7 7l1 12.5h8L17 7M10.5 10.5v6M13.5 10.5v6") }
    val play by lazy { of("M8 5.5v13l10-6.5z") }
    val pause by lazy { of("M8.5 5.5v13M15.5 5.5v13") }
    val up by lazy { of("M12 19V8m-5 5 5-5 5 5M6 4.5h12") }
    val retry by lazy { of("M19 12a7 7 0 1 1-2.2-5.1M19 4v4.5h-4.5") }
    val media by lazy { of("M4 6h16v12H4zM10 9.5v5l4.5-2.5z") }
    val sound by lazy { of("M4 10v4M8 7v10M12 4v16M16 8v8M20 10.5v3") }
    val next by lazy { of("M9.5 5.5 16 12l-6.5 6.500") }
    val file by lazy { of("M7 3.5h7l4 4V20.5H7zM14 3.5V8h4M11 10.5h2M11 13h2M11 15.5h2") }
    val shield by lazy { of("M12 3.5 19 6v5.5c0 4.5-3 7.5-7 9-4-1.5-7-4.5-7-9V6zM9 12l2 2 4-4") }
    val search by lazy { of("M10.5 17a6.5 6.5 0 1 0 0-13 6.5 6.5 0 0 0 0 13zM15.5 15.5 20 20") }
}

private fun picture(context: Context, uri: Uri): Bitmap? = runCatching {
    if (Build.VERSION.SDK_INT >= 29 && uri.authority == "media") return@runCatching context.contentResolver.loadThumbnail(uri, Size(320, 200), null)
    val r = MediaMetadataRetriever()
    try {
        r.setDataSource(context, uri)
        r.embeddedPicture?.let { android.graphics.BitmapFactory.decodeByteArray(it, 0, it.size) }
            ?: if (Build.VERSION.SDK_INT >= 27) r.getScaledFrameAtTime(1_000_000, MediaMetadataRetriever.OPTION_CLOSEST_SYNC, 320, 200) else r.frameAtTime
    } finally {
        r.release()
    }
}.getOrNull()

/** What a saved file looks like, or a sign for what it will be. */
@Composable
fun Thumbnail(file: String?, sound: Boolean, remote: String? = null, ext: String? = null) {
    val context = LocalContext.current
    var image by remember(file) { mutableStateOf<Bitmap?>(null) }
    // A zip or an installer has no picture: do not open it to look for one.
    val pictured = ext == null || ext in PICTURED
    LaunchedEffect(file) { if (file != null && pictured) image = withContext(Dispatchers.IO) { picture(context, Uri.parse(file)) } }
    Box(Modifier.size(84.dp, 54.dp).clip(RoundedCornerShape(11.dp)).background(MaterialTheme.colorScheme.secondaryContainer), contentAlignment = Alignment.Center) {
        val b = image
        if (b != null) Image(b.asImageBitmap(), null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
        else if (remote != null) Remote(remote, Modifier.fillMaxSize())
        else if (ext != null && file != null && !pictured) Text(ext.uppercase().take(4).ifBlank { "FILE" }, style = MaterialTheme.typography.labelLarge, color = MaterialTheme.colorScheme.secondary)
        else Icon(if (sound) Icons.sound else if (file == null) Icons.down else Icons.media, null, tint = MaterialTheme.colorScheme.secondary)
    }
}

/** Files that can have a picture of their own. */
private val PICTURED = setOf("mp4", "m4v", "mov", "mkv", "webm", "avi", "3gp", "mp3", "m4a", "aac", "flac", "ogg", "opus", "wav", "jpg", "jpeg", "png", "gif", "webp", "heic", "avif")
