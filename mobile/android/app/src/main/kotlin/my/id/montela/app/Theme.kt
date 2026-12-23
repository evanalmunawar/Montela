package my.id.montela.app

import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.darkColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color

val Teal = Color(0xFF2DD4BF)
val Purple = Color(0xFF8B5CF6)
/** Merah playhead, dipakai juga untuk aksi potong. */
val Accent = Color(0xFFFF3B30)

private val MontelaColors = darkColorScheme(
    primary = Teal,
    onPrimary = Color(0xFF06201C),
    primaryContainer = Color(0xFF3B2E66),
    onPrimaryContainer = Color.White,
    secondary = Purple,
    background = Color(0xFF12131A),
    surface = Color(0xFF12131A),
    surfaceVariant = Color(0xFF252735),
    surfaceContainer = Color(0xFF1B1D27),
)

@Composable
fun MontelaTheme(content: @Composable () -> Unit) =
    MaterialTheme(colorScheme = MontelaColors, content = content)
