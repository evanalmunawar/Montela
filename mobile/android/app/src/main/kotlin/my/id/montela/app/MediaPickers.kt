package my.id.montela.app

import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import android.net.Uri

/**
 * Pembungkus tipis `ActivityResultContracts.GetContent` untuk memilih SATU
 * file media (video/gambar/audio) dari penyedia manapun (Files app, Google
 * Photos, dll) lewat system picker Android -- tidak perlu permission
 * storage eksplisit karena pakai Storage Access Framework (content:// URI
 * scoped sementara), sama filosofinya dengan `<input type="file">` di
 * `VideoImport.tsx`/`ImageImport.tsx`/`AudioImport.tsx` web.
 *
 * `mimeType` membatasi jenis file yang muncul di picker, mis. "video" + wildcard.
 */
@Composable
fun rememberMediaPickerLauncher(
    mimeType: String,
    onPicked: (Uri) -> Unit,
): () -> Unit {
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.GetContent()) { uri ->
        if (uri != null) onPicked(uri)
    }
    return remember(mimeType) { { launcher.launch(mimeType) } }
}
