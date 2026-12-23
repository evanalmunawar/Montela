package my.id.montela.app

import android.content.ContentValues
import android.content.Context
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import java.io.File
import java.io.IOException

/** [uri] null berarti tidak bisa dibagikan (Android 8-9). */
data class SavedVideo(val location: String, val uri: android.net.Uri?)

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
        val target = source.copyTo(File(dir, source.name), overwrite = true)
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
    return SavedVideo("Galeri > Movies/Montela", uri)
}
