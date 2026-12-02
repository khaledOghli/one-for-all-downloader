package dev.oneforall.app

import android.content.ContentValues
import android.content.Context
import android.net.Uri
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import androidx.documentfile.provider.DocumentFile
import java.io.File

/** Puts files where people find them. */
object Saver {
    fun save(c: Context, file: File, audio: Boolean): Pair<Uri, String> {
        val mime = mimeOf(file.name)
        Settings(c).folder?.let { tree ->
            val dir = DocumentFile.fromTreeUri(c, tree)
            val target = if (dir?.canWrite() == true) dir.createFile(mime, file.name) else null
            if (target != null) {
                c.contentResolver.openOutputStream(target.uri)!!.use { out -> file.inputStream().use { it.copyTo(out, 1 shl 20) } }
                return target.uri to (target.name ?: file.name)
            }
        }
        if (Build.VERSION.SDK_INT >= 29) {
            val base = when { audio -> MediaStore.Audio.Media.EXTERNAL_CONTENT_URI; mime.startsWith("video/") -> MediaStore.Video.Media.EXTERNAL_CONTENT_URI; mime.startsWith("image/") -> MediaStore.Images.Media.EXTERNAL_CONTENT_URI; else -> MediaStore.Downloads.EXTERNAL_CONTENT_URI }
            val where = when { audio -> Environment.DIRECTORY_MUSIC; mime.startsWith("video/") -> Environment.DIRECTORY_MOVIES; mime.startsWith("image/") -> Environment.DIRECTORY_PICTURES; else -> Environment.DIRECTORY_DOWNLOADS }
            val values = ContentValues().apply {
                put(MediaStore.MediaColumns.DISPLAY_NAME, file.name)
                put(MediaStore.MediaColumns.MIME_TYPE, mime)
                put(MediaStore.MediaColumns.RELATIVE_PATH, "$where/One for All")
                put(MediaStore.MediaColumns.IS_PENDING, 1)
            }
            val uri = c.contentResolver.insert(base, values) ?: error("ERROR: The file could not be saved on this phone")
            try {
                c.contentResolver.openOutputStream(uri)!!.use { out -> file.inputStream().use { it.copyTo(out, 1 shl 20) } }
                c.contentResolver.update(uri, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
            } catch (e: Throwable) {
                c.contentResolver.delete(uri, null, null)
                throw e
            }
            return uri to file.name
        }
        @Suppress("DEPRECATION")
        val dir = File(Environment.getExternalStoragePublicDirectory(if (audio) Environment.DIRECTORY_MUSIC else Environment.DIRECTORY_MOVIES), "One for All").apply { mkdirs() }
        var target = File(dir, file.name)
        var n = 2
        while (!target.createNewFile()) target = File(dir, "${file.nameWithoutExtension} ($n).${file.extension}").also { n++ }
        file.copyTo(target, overwrite = true)
        android.media.MediaScannerConnection.scanFile(c, arrayOf(target.path), null, null)
        return FileProvider.getUriForFile(c, "dev.oneforall.app.files", target) to target.name
    }

    fun mimeOf(name: String): String {
        val ext = name.substringAfterLast('.', "").lowercase()
        // Android calls M4A an MP3 here, and would then rename the file.
        return when (ext) { "m4a" -> "audio/mp4"; "mkv" -> "video/x-matroska"; "opus" -> "audio/ogg"; else -> MimeTypeMap.getSingleton().getMimeTypeFromExtension(ext) ?: "application/octet-stream" }
    }
}
