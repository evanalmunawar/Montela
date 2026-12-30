// Disalin CI ke folder android/ hasil `flutter create`.
package my.id.montela.montela_studio

import android.content.ContentValues
import android.os.Build
import android.os.Environment
import android.provider.MediaStore
import io.flutter.embedding.android.FlutterActivity
import io.flutter.embedding.engine.FlutterEngine
import io.flutter.plugin.common.MethodChannel
import java.io.File
import java.io.IOException
import kotlin.concurrent.thread

class MainActivity : FlutterActivity() {
    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "montela/gallery")
            .setMethodCallHandler { call, result ->
                val path = call.argument<String>("path")
                if (call.method != "save" || path == null) {
                    result.notImplemented()
                    return@setMethodCallHandler
                }
                thread {
                    val saved = runCatching { save(File(path)) }
                    runOnUiThread {
                        saved.fold(
                            { result.success(it) },
                            { result.error("gagal", it.message, null) },
                        )
                    }
                }
            }
    }

    /** Android 10+: galeri (Movies/Montela). Android 8-9: folder milik app, tanpa izin storage. */
    private fun save(source: File): String {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            val dir = getExternalFilesDir(Environment.DIRECTORY_MOVIES)
                ?: throw IOException("Penyimpanan tidak tersedia")
            var target = File(dir, source.name)
            var number = 1
            while (target.exists()) target = File(dir, "${source.nameWithoutExtension} (${++number}).mp4")
            source.copyTo(target)
            source.delete()
            return target.absolutePath
        }
        val values = ContentValues().apply {
            put(MediaStore.Video.Media.DISPLAY_NAME, source.name)
            put(MediaStore.Video.Media.MIME_TYPE, "video/mp4")
            put(MediaStore.Video.Media.RELATIVE_PATH, Environment.DIRECTORY_MOVIES + "/Montela")
            put(MediaStore.Video.Media.IS_PENDING, 1)
        }
        val uri = contentResolver.insert(MediaStore.Video.Media.EXTERNAL_CONTENT_URI, values)
            ?: throw IOException("Gagal membuat file di galeri")
        try {
            val output = contentResolver.openOutputStream(uri) ?: throw IOException("Gagal menulis ke galeri")
            output.use { out -> source.inputStream().use { it.copyTo(out) } }
            values.clear()
            values.put(MediaStore.Video.Media.IS_PENDING, 0)
            contentResolver.update(uri, values, null, null)
        } catch (e: Exception) {
            contentResolver.delete(uri, null, null)
            throw e
        }
        source.delete()
        return "Galeri > Movies/Montela"
    }
}
