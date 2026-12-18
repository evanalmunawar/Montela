package my.id.montela.app

import android.graphics.Bitmap
import android.os.Bundle
import android.util.Log
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.unit.dp
import java.nio.ByteBuffer
import uniffi.montela_mobile.MontelaEngine

/**
 * Skeleton UI mobile dasar (Fase 4 item 2, lihat docs/mobile-architecture.md).
 *
 * Satu layar yang membuat sesi [MontelaEngine] (lewat binding uniffi,
 * mobile/rust/), render SATU frame dari timeline kosong (bukti bahwa
 * binding Rust<->Kotlin benar-benar jalan end-to-end: engine Rust, lewat
 * uniffi, sampai tampil di layar Android), dan menampilkannya sebagai
 * [Bitmap] di Compose `Image`.
 *
 * BELUM ada: import media, timeline UI, editing -- ini cuma proof-of-concept
 * minimal "engine Rust nyambung ke Android" sebelum UI editor sungguhan
 * dibangun di atasnya, sama fungsinya dengan `EnginePreview.tsx` di web
 * (proof-of-concept render WASM ke `<canvas>` sebelum `Timeline.tsx` dibangun).
 */
class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContent {
            MaterialTheme {
                Surface(modifier = Modifier.fillMaxSize()) {
                    EnginePreviewScreen()
                }
            }
        }
    }
}

private const val TAG = "MontelaEnginePreview"

@Composable
fun EnginePreviewScreen() {
    val outputWidth = 64
    val outputHeight = 64

    // Skeleton proof-of-concept ini SEBELUMNYA memanggil MontelaEngine (lewat
    // binding uniffi, native .so di jniLibs/) langsung di dalam `remember {}`
    // tanpa try/catch sama sekali -- kalau native library gagal di-load
    // (mis. UnsatisfiedLinkError: ABI .so tidak cocok dengan device, APK
    // debug lama yang belum sempat berisi jniLibs lengkap, atau exception
    // lain dari sisi Rust/uniffi), exception itu propagate sampai ke
    // Compose runtime dan bikin SELURUH app force-close instan saat dibuka,
    // tanpa pesan apa pun ke pengguna. Sekarang dibungkus try/catch supaya
    // kegagalan ini TAMPIL sebagai pesan error di layar, bukan crash total.
    var errorMessage by remember { mutableStateOf<String?>(null) }
    val bitmap = remember {
        try {
            // Timeline kosong -- frame hasil render_at akan transparan penuh
            // (sama seperti test
            // `render_at_without_clips_returns_blank_transparent_frame` di
            // mobile/rust/src/lib.rs). Tujuan layar ini cuma membuktikan
            // binding-nya jalan, bukan menampilkan hasil edit sungguhan.
            val engine = MontelaEngine("Proof of Concept", outputWidth.toUInt(), outputHeight.toUInt())
            val rgba = engine.renderAt(0L)

            val bmp = Bitmap.createBitmap(outputWidth, outputHeight, Bitmap.Config.ARGB_8888)
            bmp.copyPixelsFromBuffer(ByteBuffer.wrap(rgbaToArgbBytes(rgba, outputWidth, outputHeight)))
            bmp
        } catch (e: Throwable) {
            // Tangkap SEMUA Throwable (bukan cuma Exception) -- kegagalan
            // load native library via JNA muncul sebagai UnsatisfiedLinkError,
            // yang merupakan subclass Error, bukan Exception, jadi tidak
            // ketangkap `catch (e: Exception)`.
            Log.e(TAG, "Gagal inisialisasi/render MontelaEngine", e)
            errorMessage = e.message ?: e.javaClass.simpleName
            null
        }
    }

    Column(modifier = Modifier.padding(16.dp)) {
        Text("Montela — proof of concept engine Rust di Android")
        if (bitmap != null) {
            Image(bitmap = bitmap.asImageBitmap(), contentDescription = "Preview frame dari engine Rust")
        } else {
            Text("Gagal memuat engine: ${errorMessage ?: "tidak diketahui"}")
            Text("Lihat Logcat (tag \"$TAG\") untuk detail lengkap.")
        }
    }
}

/**
 * `MontelaEngine.renderAt` mengembalikan byte RGBA8 row-major straight alpha
 * (lihat dokumentasi `render_at` di mobile/rust/src/lib.rs). `Bitmap.Config.ARGB_8888`
 * Android butuh urutan byte ARGB per pixel (bukan RGBA) di buffer yang
 * di-copy lewat `copyPixelsFromBuffer` -- fungsi ini menukar urutan channel
 * tiap pixel, TIDAK mengubah nilai warna sama sekali.
 */
private fun rgbaToArgbBytes(rgba: ByteArray, width: Int, height: Int): ByteArray {
    val out = ByteArray(width * height * 4)
    var i = 0
    while (i < rgba.size) {
        val r = rgba[i]
        val g = rgba[i + 1]
        val b = rgba[i + 2]
        val a = rgba[i + 3]
        out[i] = b
        out[i + 1] = g
        out[i + 2] = r
        out[i + 3] = a
        i += 4
    }
    return out
}
