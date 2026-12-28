package my.id.montela.app

import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.MediaMetadataRetriever
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Button
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Rect
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import kotlin.math.max
import kotlin.math.roundToInt

/** Gambar untuk ditampilkan di layar crop: foto diperkecil, video diambil frame pertamanya. */
private fun loadCropBitmap(media: ImportedMedia): Bitmap? = try {
    val path = media.localPath
    when {
        path == null -> null
        media.kind == MediaKind.VIDEO -> {
            val retriever = MediaMetadataRetriever()
            try {
                retriever.setDataSource(path)
                retriever.getFrameAtTime(0L)
            } finally {
                retriever.release()
            }
        }
        else -> {
            val options = BitmapFactory.Options().apply {
                inSampleSize = (max(media.width, media.height) / 2048).coerceAtLeast(1)
            }
            BitmapFactory.decodeFile(path, options)
        }
    }
} catch (e: Exception) {
    null
}

/** Bingkai crop di tengah area, rasionya mengikuti klip. */
private fun cropFrame(area: Size, ratio: Float): Rect {
    var width = area.width * 0.85f
    var height = width / ratio
    if (height > area.height * 0.85f) {
        height = area.height * 0.85f
        width = height * ratio
    }
    return Rect(Offset((area.width - width) / 2, (area.height - height) / 2), Size(width, height))
}

/** Ukuran gambar di layar; sama dengan cara engine menutupi bidangnya. */
private fun covered(bitmap: Bitmap, frame: Rect, zoom: Float): Size {
    val scale = max(frame.width / bitmap.width, frame.height / bitmap.height) * zoom
    return Size(bitmap.width * scale, bitmap.height * scale)
}

/** Geser dengan satu jari, cubit untuk zoom; bingkainya selalu tertutup penuh. */
@Composable
fun FillCropDialog(
    viewModel: EditorViewModel,
    clipId: String,
    fill: UiFillMedia,
    atUs: Long,
    onDismiss: () -> Unit,
    onDone: (zoom: Float, x: Float, y: Float) -> Unit,
) {
    val ratio = remember(clipId) { viewModel.fillRatio(clipId, atUs).coerceIn(0.05f, 20f) }
    val media = viewModel.mediaOf(fill.sourceId)
    val bitmap by produceState<Bitmap?>(null, fill.sourceId) {
        value = withContext(Dispatchers.IO) { media?.let(::loadCropBitmap) }
    }
    var zoom by remember(fill.sourceId) { mutableFloatStateOf(fill.zoom.at(atUs)) }
    var x by remember(fill.sourceId) { mutableFloatStateOf(fill.x.at(atUs)) }
    var y by remember(fill.sourceId) { mutableFloatStateOf(fill.y.at(atUs)) }

    Dialog(onDismissRequest = onDismiss, properties = DialogProperties(usePlatformDefaultWidth = false)) {
        Column(Modifier.fillMaxSize().background(Color.Black).safeDrawingPadding()) {
            Text("Geser dan cubit untuk mengatur", color = Color.White, modifier = Modifier.padding(16.dp))
            val image = bitmap
            Canvas(
                Modifier.weight(1f).fillMaxWidth().pointerInput(image) {
                    if (image == null) return@pointerInput
                    detectTransformGestures { _, pan, pinch, _ ->
                        zoom = (zoom * pinch).coerceIn(1f, 5f)
                        val frame = cropFrame(Size(size.width.toFloat(), size.height.toFloat()), ratio)
                        val drawn = covered(image, frame, zoom)
                        val spareX = drawn.width - frame.width
                        val spareY = drawn.height - frame.height
                        if (spareX > 0.5f) x = (x - pan.x / spareX).coerceIn(0f, 1f)
                        if (spareY > 0.5f) y = (y - pan.y / spareY).coerceIn(0f, 1f)
                    }
                },
            ) {
                val frame = cropFrame(size, ratio)
                if (image != null) {
                    val drawn = covered(image, frame, zoom)
                    drawImage(
                        image.asImageBitmap(),
                        dstOffset = IntOffset(
                            (frame.left - (drawn.width - frame.width) * x).roundToInt(),
                            (frame.top - (drawn.height - frame.height) * y).roundToInt(),
                        ),
                        dstSize = IntSize(drawn.width.roundToInt(), drawn.height.roundToInt()),
                    )
                }
                // Bagian di luar bingkai diredupkan.
                val shade = Color.Black.copy(alpha = 0.65f)
                drawRect(shade, Offset.Zero, Size(size.width, frame.top))
                drawRect(shade, Offset(0f, frame.bottom), Size(size.width, size.height - frame.bottom))
                drawRect(shade, Offset(0f, frame.top), Size(frame.left, frame.height))
                drawRect(shade, Offset(frame.right, frame.top), Size(size.width - frame.right, frame.height))
                drawRect(Color.White, frame.topLeft, frame.size, style = Stroke(3f))
            }
            Row(
                Modifier.fillMaxWidth().padding(16.dp),
                horizontalArrangement = Arrangement.SpaceBetween,
            ) {
                TextButton(onClick = onDismiss) { Text("Batal") }
                Button(onClick = { onDone(zoom, x, y) }) { Text("Pakai") }
            }
        }
    }
}
