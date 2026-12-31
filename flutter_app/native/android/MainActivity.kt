// Disalin CI ke folder android/ hasil `flutter create`.
package my.id.montela.montela_studio

import android.Manifest
import android.content.ContentValues
import android.content.pm.PackageManager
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
    private var pendingMic: MethodChannel.Result? = null

    override fun onRequestPermissionsResult(code: Int, permissions: Array<out String>, results: IntArray) {
        super.onRequestPermissionsResult(code, permissions, results)
        if (code != MIC_REQUEST) return
        pendingMic?.success(results.firstOrNull() == PackageManager.PERMISSION_GRANTED)
        pendingMic = null
    }

    private fun askMicrophone(result: MethodChannel.Result) {
        if (checkSelfPermission(Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED) {
            result.success(true)
            return
        }
        pendingMic = result
        requestPermissions(arrayOf(Manifest.permission.RECORD_AUDIO), MIC_REQUEST)
    }

    override fun configureFlutterEngine(flutterEngine: FlutterEngine) {
        super.configureFlutterEngine(flutterEngine)
        MethodChannel(flutterEngine.dartExecutor.binaryMessenger, "montela/gallery")
            .setMethodCallHandler { call, result ->
                if (call.method == "microphone") {
                    askMicrophone(result)
                    return@setMethodCallHandler
                }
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

    /** Android 10+: galeri, musik, atau unduhan. Android 8-9: folder milik app, tanpa izin storage. */
    private fun save(source: File): String {
        val (folder, mime, place) = when (source.extension.lowercase()) {
            "mp3" -> Triple(Environment.DIRECTORY_MUSIC, "audio/mpeg", "Musik > Montela")
            "zip" -> Triple(Environment.DIRECTORY_DOWNLOADS, "application/zip", "Unduhan > Montela")
            else -> Triple(Environment.DIRECTORY_MOVIES, "video/mp4", "Galeri > Movies/Montela")
        }
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.Q) {
            val dir = getExternalFilesDir(folder) ?: throw IOException("Penyimpanan tidak tersedia")
            var target = File(dir, source.name)
            var number = 1
            while (target.exists()) {
                target = File(dir, "${source.nameWithoutExtension} (${++number}).${source.extension}")
            }
            source.copyTo(target)
            source.delete()
            return target.absolutePath
        }
        val collection = when (folder) {
            Environment.DIRECTORY_MUSIC -> MediaStore.Audio.Media.EXTERNAL_CONTENT_URI
            Environment.DIRECTORY_DOWNLOADS -> MediaStore.Downloads.EXTERNAL_CONTENT_URI
            else -> MediaStore.Video.Media.EXTERNAL_CONTENT_URI
        }
        val values = ContentValues().apply {
            put(MediaStore.MediaColumns.DISPLAY_NAME, source.name)
            put(MediaStore.MediaColumns.MIME_TYPE, mime)
            put(MediaStore.MediaColumns.RELATIVE_PATH, "$folder/Montela")
            put(MediaStore.MediaColumns.IS_PENDING, 1)
        }
        val uri = contentResolver.insert(collection, values) ?: throw IOException("Gagal membuat file")
        try {
            val output = contentResolver.openOutputStream(uri) ?: throw IOException("Gagal menulis file")
            output.use { out -> source.inputStream().use { it.copyTo(out) } }
            values.clear()
            values.put(MediaStore.MediaColumns.IS_PENDING, 0)
            contentResolver.update(uri, values, null, null)
        } catch (e: Exception) {
            contentResolver.delete(uri, null, null)
            throw e
        }
        source.delete()
        return place
    }

    private companion object {
        const val MIC_REQUEST = 7
    }
}
