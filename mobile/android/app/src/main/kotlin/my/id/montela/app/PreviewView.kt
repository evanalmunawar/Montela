package my.id.montela.app

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.onSizeChanged

/**
 * Tampilkan [bitmap] hasil `MontelaEngine.renderAt` (lihat
 * [EditorViewModel.renderAtPlayhead]) sebagai preview frame saat ini --
 * mirror peran `EnginePreview.tsx` web (`<canvas>` yang digambar ulang tiap
 * posisi playhead berubah).
 *
 * Kalau [onTransformPan]/[onTransformZoom] diberikan (clip sedang terpilih,
 * lihat [MainActivity]), area preview JUGA menangkap gesture drag (geser
 * posisi) dan pinch (ubah skala) satu/dua jari lewat `detectTransformGestures`
 * -- delta pixel LAYAR dikonversi ke delta pixel OUTPUT video (lihat
 * [outputWidth]/`displayedWidthPx`) sebelum diteruskan ke pemanggil, supaya
 * [EditorViewModel.moveClipTransform] selalu menerima satuan yang konsisten
 * dengan `position_x`/`position_y` Rust (pixel pada resolusi OUTPUT render,
 * BUKAN pixel layar HP yang bisa beda-beda density/ukuran).
 */
@Composable
fun PreviewView(
    bitmap: Bitmap?,
    aspectRatio: Float,
    outputWidth: Int,
    modifier: Modifier = Modifier,
    onTransformPan: ((deltaX: Double, deltaY: Double) -> Unit)? = null,
    onTransformZoom: ((scaleFactor: Double) -> Unit)? = null,
) {
    var displayedWidthPx by androidx.compose.runtime.remember { androidx.compose.runtime.mutableStateOf(1) }

    // Gesture hidup lebih lama dari satu composition: selalu panggil callback terbaru.
    val pan_ by rememberUpdatedState(onTransformPan)
    val zoom_ by rememberUpdatedState(onTransformZoom)

    Box(
        modifier = modifier
            .aspectRatio(aspectRatio)
            .background(Color.Black)
            .onSizeChanged { size -> displayedWidthPx = size.width.coerceAtLeast(1) }
            .let { base ->
                if (onTransformPan == null && onTransformZoom == null) {
                    base
                } else {
                    base.pointerInput(outputWidth) {
                        detectTransformGestures { _, pan, zoom, _ ->
                            // Rasio pixel-output per pixel-layar -- preview
                            // selalu ditampilkan selebar `fillMaxWidth` yang
                            // mewakili `outputWidth` pixel video asli, jadi
                            // skala konversinya konstan per gesture (dihitung
                            // ulang tiap frame gesture karena `displayedWidthPx`
                            // bisa berubah kalau layar diputar/di-resize).
                            val outputPerScreenPixel = outputWidth.toFloat() / displayedWidthPx.toFloat()
                            if (pan.x != 0f || pan.y != 0f) {
                                pan_?.invoke(
                                    (pan.x * outputPerScreenPixel).toDouble(),
                                    (pan.y * outputPerScreenPixel).toDouble(),
                                )
                            }
                            if (zoom != 1f) {
                                zoom_?.invoke(zoom.toDouble())
                            }
                        }
                    }
                }
            },
        contentAlignment = Alignment.Center,
    ) {
        if (bitmap != null) {
            Image(
                bitmap = bitmap.asImageBitmap(),
                contentDescription = "Preview timeline",
                modifier = Modifier.fillMaxSize(),
            )
        } else {
            Text("Memuat preview...", color = Color.White, style = MaterialTheme.typography.bodySmall)
        }
    }
}

/** Lapisan di atas preview: ketukan mengambil warna pixel di situ. */
@Composable
fun PipetteOverlay(bitmap: Bitmap?, modifier: Modifier = Modifier, onPick: (Int?) -> Unit) {
    val image by rememberUpdatedState(bitmap)
    val pick by rememberUpdatedState(onPick)
    Box(
        modifier = modifier.pointerInput(Unit) {
            detectTapGestures { at ->
                pick(
                    image?.let {
                        val x = (at.x / size.width * it.width).toInt().coerceIn(0, it.width - 1)
                        val y = (at.y / size.height * it.height).toInt().coerceIn(0, it.height - 1)
                        it.getPixel(x, y) or 0xFF000000.toInt()
                    },
                )
            }
        },
        contentAlignment = Alignment.TopCenter,
    ) {
        Text("Ketuk warna di preview", color = Color.White, modifier = Modifier.background(Color(0x99000000)))
    }
}
