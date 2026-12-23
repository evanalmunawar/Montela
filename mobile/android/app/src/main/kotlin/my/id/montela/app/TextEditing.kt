package my.id.montela.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.FilterChip
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Slider
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

private val TEXT_COLORS = listOf(
    0xFFFFFFFF, 0xFF000000, 0xFFFF3B30, 0xFFFFCC00, 0xFF34C759, 0xFF2DD4BF, 0xFF007AFF, 0xFF8B5CF6,
).map { it.toInt() }

/** Satu baris teks (engine belum mendukung teks multi-baris). */
@Composable
fun TextInputDialog(title: String, initial: String, onDismiss: () -> Unit, onConfirm: (String) -> Unit) {
    var value by remember { mutableStateOf(initial) }
    AlertDialog(
        onDismissRequest = onDismiss,
        title = { Text(title) },
        text = { OutlinedTextField(value = value, onValueChange = { value = it }, singleLine = true) },
        confirmButton = {
            TextButton(onClick = { onConfirm(value) }, enabled = value.isNotBlank()) { Text("OK") }
        },
        dismissButton = { TextButton(onClick = onDismiss) { Text("Batal") } },
    )
}

/** Ukuran, warna, dan tebal huruf klip teks terpilih. */
@Composable
fun TextStylePanel(text: UiText, onPickFont: () -> Unit, onChange: ((UiText) -> UiText) -> Unit) {
    Column(modifier = Modifier.fillMaxWidth().padding(horizontal = 12.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            TextButton(onClick = onPickFont) { Text(text.font ?: "Font", maxLines = 1) }
            Text("Ukuran", style = MaterialTheme.typography.labelSmall)
            Slider(
                value = text.size,
                onValueChange = { size -> onChange { it.copy(size = size) } },
                valueRange = MIN_TEXT_SIZE..MAX_TEXT_SIZE,
                modifier = Modifier.weight(1f).padding(horizontal = 8.dp),
            )
            FilterChip(
                selected = text.bold,
                onClick = { onChange { it.copy(bold = !it.bold) } },
                label = { Text("Tebal") },
            )
        }
        Row(modifier = Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.SpaceBetween) {
            for (color in TEXT_COLORS) {
                Box(
                    modifier = Modifier
                        .size(28.dp)
                        .background(Color(color), CircleShape)
                        .border(
                            if (color == text.color) 3.dp else 1.dp,
                            if (color == text.color) MaterialTheme.colorScheme.primary else Color.Gray,
                            CircleShape,
                        )
                        .clickable { onChange { it.copy(color = color) } },
                )
            }
        }
    }
}
