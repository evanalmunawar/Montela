package my.id.montela.app

import android.content.Context
import android.net.Uri
import java.io.File
import java.io.IOException
import java.net.HttpURLConnection
import java.net.URL

/** Satu keluarga font Google Fonts; baris di `assets/fonts.txt`. */
data class FontEntry(val name: String, val dir: String, val regular: String, val bold: String)

/** Daftar font bawaan app; file-nya baru diunduh saat dipilih, lalu disimpan. */
class FontStore(private val context: Context) {
    private val root = File(context.filesDir, "fonts")

    val catalog: List<FontEntry> by lazy {
        context.assets.open("fonts.txt").bufferedReader().useLines { lines ->
            lines.map { it.split("|") }.filter { it.size == 4 }
                .map { FontEntry(it[0], it[1], it[2], it[3]) }.toList()
        }
    }

    private fun folder(entry: FontEntry) = File(root, entry.name.replace(Regex("[^A-Za-z0-9]"), "_"))

    fun isDownloaded(entry: FontEntry) = File(folder(entry), "done").exists()

    /** File semua font yang sudah diunduh, untuk didaftarkan saat app dibuka. */
    fun downloadedFiles(): List<File> =
        root.listFiles()?.filter { File(it, "done").exists() }
            ?.flatMap { dir -> dir.listFiles()?.filter { it.name.endsWith(".ttf") }.orEmpty() }
            .orEmpty()

    /** Unduh kalau belum ada, kembalikan file-nya (biasa dulu, lalu tebal). Blocking. */
    fun fetch(entry: FontEntry): List<File> {
        val dir = folder(entry)
        val files = listOf("regular.ttf" to entry.regular, "bold.ttf" to entry.bold).filter { it.second.isNotEmpty() }
        if (!isDownloaded(entry)) {
            dir.mkdirs()
            for ((local, remote) in files) {
                val url = "https://raw.githubusercontent.com/google/fonts/main/${entry.dir}/${Uri.encode(remote)}"
                val connection = URL(url).openConnection() as HttpURLConnection
                connection.connectTimeout = 15_000
                connection.readTimeout = 30_000
                try {
                    if (connection.responseCode != 200) throw IOException("HTTP ${connection.responseCode}")
                    connection.inputStream.use { input -> File(dir, local).outputStream().use { input.copyTo(it) } }
                } finally {
                    connection.disconnect()
                }
            }
            File(dir, "done").createNewFile()
        }
        return files.map { File(dir, it.first) }
    }
}
