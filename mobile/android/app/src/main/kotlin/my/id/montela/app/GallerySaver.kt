package my.id.montela.app

import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import java.io.File
import java.io.IOException

/** [uri] null berarti tidak bisa dibagikan (Android 8-9). */
data class SavedVideo(val location: String, val uri: android.net.Uri?, val mime: String = "video/mp4")

/**
 * Pindahkan hasil export dari cache ke tempat yang bisa diakses user.
 * Android 10+: galeri (Movies/Montela) lewat MediaStore, tanpa izin tambahan.
 * Android 8-9: folder Movies milik app (tidak muncul di galeri, hindari izin storage).
 * Kembalikan keterangan lokasi untuk ditampilkan.
 */
fun saveVideoToGallery(context: Context, source: File): SavedVideo {
    if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
        val dir = context.getExternalFilesDir(Environment.DIRECTORY_MOVIES)
            ?: throw IOException("Penyimpanan tidak tersedia")
        val target = source.copyTo(freeFile(dir, source.name))
        source.delete()
        return SavedVideo(target.absolutePath, null)
    }

    val resolver = context.contentResolver
    val values = ContentValues().apply {
        put(MediaStore.Video.Media.DISPLAY_NAME, source.name)
        put(MediaStore.Video.Media.MIME_TYPE, "video/mp4")
        put(MediaStore.Video.Media.RELATIVE_PATH, Environment.DIRECTORY_MOVIES + "/Montela")
        put(MediaStore.Video.Media.IS_PENDING, 1)
    }
    val uri = resolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, values)
        ?: throw IOException("Gagal membuat file di galeri")
    try {
        val output = resolver.openOutputStream(uri) ?: throw IOException("Gagal menulis ke galeri")
        output.use { out -> source.inputStream().use { it.copyTo(out) } }
        values.clear()
        values.put(MediaStore.Video.Media.IS_PENDING, 0)
        resolver.update(uri, values, null, null)
    } catch (e: Exception) {
        resolver.delete(uri, null, null)
        throw e
    }
    source.delete()
    return SavedVideo("Galeri > Movies/Montela/${resolver.displayName(uri) ?: source.name}", uri)
}

/** Nama yang benar-benar dipakai; MediaStore menambah " (1)" kalau sudah ada. */
private fun android.content.ContentResolver.displayName(uri: android.net.Uri): String? =
    query(uri, arrayOf(MediaStore.MediaColumns.DISPLAY_NAME), null, null, null)?.use {
        if (it.moveToFirst()) it.getString(0) else null
    }

/** [name] di [dir] tanpa menimpa hasil ekspor sebelumnya. */
private fun freeFile(dir: File, name: String): File {
    val stem = name.substringBeforeLast('.')
    val extension = name.substringAfterLast('.')
    return generateSequence(1) { it + 1 }
        .map { File(dir, if (it == 1) name else "$stem ($it).$extension") }
        .first { !it.exists() }
}

/** Hasil ekspor di penyimpanan umum: MP3 ke Music/Montela, ZIP ke Documents/Montela. */
class PublicFile(private val context: Context, val name: String, private val mime: String, private val folder: String) {
    private val resolver = context.contentResolver
    private var uri: android.net.Uri? = null
    private var file: File? = null

    fun open(): java.io.OutputStream {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            // Android 8-9: folder milik app, tanpa izin penyimpanan.
            val dir = context.getExternalFilesDir(folder) ?: throw IOException("Penyimpanan tidak tersedia")
            return freeFile(dir, name).also { file = it }.outputStream()
        }
        val collection = if (mime.startsWith("audio/")) MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
        else MediaStore.Files.getContentUri("external")
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, name)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Montela")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val created = resolver.insert(collection, values) ?: throw IOException("Gagal membuat file")
        uri = created
        return resolver.openOutputStream(created) ?: throw IOException("Gagal menulis file")
    }

    fun publish(): SavedVideo {
        val created = uri ?: return SavedVideo(file!!.absolutePath, null, mime)
        resolver.update(created, ContentValues().apply { put(MediaStore.MediaColumns.IS_PENDING, 0) }, null, null)
        return SavedVideo("$folder/Montela/${resolver.displayName(created) ?: name}", created, mime)
    }

    /** Buang file setengah jadi. */
    fun discard() {
        uri?.let { resolver.delete(it, null, null) }
        file?.delete()
    }
}
