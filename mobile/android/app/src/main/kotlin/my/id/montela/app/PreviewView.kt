package my.id.montela.app

import android.graphics.Bitmap
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap

/**
 * Tampilkan [bitmap] hasil `MontelaEngine.renderAt` (lihat
 * [EditorViewModel.renderAtPlayhead]) sebagai preview frame saat ini --
 * mirror peran `EnginePreview.tsx` web (`<canvas>` yang digambar ulang tiap
 * posisi playhead berubah).
 */
@Composable
fun PreviewView(bitmap: Bitmap?, aspectRatio: Float, modifier: Modifier = Modifier) {
    Box(
        modifier = modifier
            .fillMaxWidth()
            .aspectRatio(aspectRatio)
            .background(Color.Black),
        contentAlignment = Alignment.Center,
    ) {
        if (bitmap != null) {
            Image(
                bitmap = bitmap.asImageBitmap(),
                contentDescription = "Preview timeline",
                modifier = Modifier.fillMaxWidth(),
            )
        } else {
            Text("Memuat preview...", color = Color.White, style = MaterialTheme.typography.bodySmall)
        }
    }
}
