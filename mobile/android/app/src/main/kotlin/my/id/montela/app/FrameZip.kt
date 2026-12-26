package my.id.montela.app

import android.graphics.Bitmap
import uniffi.montela_mobile.MontelaEngine
import java.io.OutputStream
import java.nio.ByteBuffer
import java.util.zip.Deflater
import java.util.zip.ZipEntry
import java.util.zip.ZipOutputStream

/** Render tiap frame dan masukkan ke ZIP; false kalau dibatalkan. */
fun writeFrameZip(
    engine: MontelaEngine,
    spec: ExportSpec.Frames,
    output: OutputStream,
    cancelled: () -> Boolean,
    onProgress: (done: Int, total: Int) -> Unit,
): Boolean {
    val total = spec.count
    val bitmap = Bitmap.createBitmap(spec.width, spec.height, Bitmap.Config.ARGB_8888)
    val format = if (spec.png) Bitmap.CompressFormat.PNG else Bitmap.CompressFormat.JPEG
    val extension = if (spec.png) "png" else "jpg"
    ZipOutputStream(output.buffered()).use { zip ->
        // Gambarnya sudah terkompres.
        zip.setLevel(Deflater.NO_COMPRESSION)
        for (index in 0 until total) {
            if (cancelled()) return false
            val rgba = engine.renderPreviewAt(spec.startUs + index * 1_000_000L / spec.fps, spec.scale)
            bitmap.copyPixelsFromBuffer(ByteBuffer.wrap(rgba))
            zip.putNextEntry(ZipEntry("frame_%05d.%s".format(index + 1, extension)))
            bitmap.compress(format, 92, zip)
            zip.closeEntry()
            onProgress(index + 1, total)
        }
    }
    return true
}
