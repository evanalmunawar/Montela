package my.id.montela.app

import androidx.compose.material.icons.filled.AcUnit
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.AutoAwesome
import androidx.compose.material.icons.filled.FilterNone
import androidx.compose.material.icons.filled.FormatColorFill
import androidx.compose.material.icons.filled.Layers
import androidx.compose.material.icons.filled.Wallpaper
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Animation
import androidx.compose.material.icons.filled.Category
import androidx.compose.material.icons.filled.AutoFixHigh
import androidx.compose.material.icons.filled.Brush
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Create
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCut
import androidx.compose.material.icons.filled.Crop
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.FirstPage
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.LastPage
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.LineWeight
import androidx.compose.material.icons.filled.MusicNote
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.OpenWith
import androidx.compose.material.icons.filled.Speed
import androidx.compose.material.icons.filled.TextFields
import androidx.compose.material.icons.filled.Tune
import androidx.compose.material.icons.filled.VolumeUp
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FloatingActionButton
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.unit.dp

private class Tool(val icon: ImageVector, val label: String, val enabled: Boolean = true, val onClick: () -> Unit)

private const val COLUMNS = 4

/**
 * Alat untuk klip terpilih. Isinya mengikuti jenis klip; membuka salah satu
 * panel mengganti kotak-kotak alat (tidak menumpuk), supaya preview tetap lega.
 */
@Composable
fun ToolDock(
    viewModel: EditorViewModel,
    track: UiTrack,
    clip: UiClip,
    panel: String?,
    onPanel: (String?) -> Unit,
    onEditText: () -> Unit,
    onPickFont: () -> Unit,
    onEditPoints: () -> Unit,
) {
    val kind = viewModel.importedMedia.find { it.sourceId == clip.sourceId }?.kind
    val timed = kind == MediaKind.VIDEO || kind == MediaKind.AUDIO
    val visual = track.kind == MediaKind.VIDEO || track.kind == MediaKind.SHAPE
    val shape = clip.shape
    val text = clip.text

    val tools = buildList {
        if (text != null) {
            add(Tool(Icons.Filled.Edit, "Ubah teks") { onEditText() })
            add(Tool(Icons.Filled.Tune, "Gaya teks") { onPanel("teks") })
        }
        if (shape != null) {
            add(Tool(Icons.Filled.Category, "Bentuk") { onPanel("bentuk") })
            add(Tool(Icons.Filled.Create, "Edit titik") { onEditPoints() })
            add(Tool(Icons.Filled.LineWeight, "Stroke") { onPanel("stroke") })
        }
        if (timed) {
            add(Tool(Icons.Filled.Speed, "Kecepatan") { onPanel("kecepatan") })
            add(Tool(Icons.Filled.VolumeUp, "Suara") { onPanel("volume") })
        }
        if (visual && kind == MediaKind.VIDEO) {
            add(Tool(Icons.Filled.MusicNote, "Pisah suara", clip.volume > 0f) { viewModel.detachAudio(clip.id) })
            add(Tool(Icons.Filled.AcUnit, "Bekukan") { viewModel.freezeFrame(clip.id) })
        }
        if (visual && (kind == MediaKind.VIDEO || kind == MediaKind.IMAGE)) {
            add(Tool(Icons.Filled.Crop, "Bingkai") { onPanel("bingkai") })
            add(Tool(Icons.Filled.Wallpaper, "Chroma") { onPanel("chroma") })
        }
        if (visual) add(Tool(Icons.Filled.AutoFixHigh, "Efek") { onPanel("efek") })
        if (track.kind != MediaKind.AUDIO) {
            add(Tool(Icons.Filled.Animation, "Transisi") { onPanel("transisi") })
            add(Tool(Icons.Filled.OpenWith, "Gerak") { onPanel("gerak") })
            add(Tool(Icons.Filled.AutoAwesome, "Animasi") { onPanel("animasi") })
            add(Tool(Icons.Filled.Layers, "Opacity & Blend") { onPanel("campur") })
            add(Tool(Icons.Filled.FormatColorFill, "Warna & Isi") { onPanel("warna") })
            add(Tool(Icons.Filled.FilterNone, "Border & Bayangan") { onPanel("garis") })
        }
        add(Tool(Icons.Filled.ContentCopy, "Duplikat") { viewModel.duplicateClip(clip.id) })
    }

    // Panel yang tidak berlaku untuk klip ini tidak dibuka.
    val title = when {
        panel == "teks" && text != null -> "Gaya teks"
        panel == "gerak" && track.kind != MediaKind.AUDIO -> "Gerak & posisi"
        panel == "animasi" && track.kind != MediaKind.AUDIO -> "Animasi"
        panel == "campur" && track.kind != MediaKind.AUDIO -> "Opacity & Blending"
        panel == "garis" && track.kind != MediaKind.AUDIO -> "Border & Bayangan"
        panel == "warna" && track.kind != MediaKind.AUDIO -> "Warna & Isi"
        panel == "bentuk" && shape != null -> "Bentuk"
        panel == "stroke" && shape != null -> "Stroke"
        panel == "kecepatan" && timed -> "Kecepatan"
        panel == "volume" && timed -> "Suara"
        panel == "bingkai" && visual && text == null && shape == null -> "Bingkai"
        panel == "efek" && visual -> "Efek"
        panel == "chroma" && visual && text == null && shape == null -> "Chroma key"
        panel == "transisi" && track.kind != MediaKind.AUDIO -> "Transisi"
        else -> null
    }

    Column(modifier = Modifier.fillMaxWidth().padding(bottom = 6.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            if (title != null) {
                IconButton(onClick = { onPanel(null) }) {
                    Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = "Kembali")
                }
            } else {
                Spacer(Modifier.width(16.dp))
            }
            Text(
                title ?: text?.content?.replace('\n', ' ') ?: shape?.name ?: viewModel.importedMedia.find { it.sourceId == clip.sourceId }?.displayName ?: track.name,
                style = MaterialTheme.typography.labelLarge,
                maxLines = 1,
                modifier = Modifier.weight(1f),
            )
            IconButton(onClick = { viewModel.deleteClip(track.id, clip.id) }) {
                Icon(Icons.Filled.Delete, contentDescription = "Hapus")
            }
            IconButton(onClick = { onPanel(null); viewModel.selectClip(null) }) {
                Icon(Icons.Filled.Check, contentDescription = "Selesai")
            }
        }

        when (if (title == null) null else panel) {
            "teks" -> if (text != null) TextStylePanel(text, viewModel.textSizeRange, onPickFont = onPickFont, onPreset = viewModel::applyTextPreset, onChange = viewModel::updateText)
            "gerak" -> MotionPanel(viewModel, clip)
            "animasi" -> AnimPanel(viewModel, clip)
            "campur" -> BlendPanel(viewModel, clip)
            "garis" -> LayerStylePanel(viewModel, clip)
            "warna" -> FillPanel(viewModel, clip)
            "bentuk" -> if (shape != null) ShapePanel(shape, viewModel::updateShape)
            "stroke" -> StrokePanel(viewModel, clip)
            "kecepatan" -> SpeedPanel(clip, viewModel::setSpeed)
            "volume" -> VolumePanel(clip, viewModel::updateSelected)
            "bingkai" -> FramePanel(clip.framing, viewModel::setFraming)
            "chroma" -> ChromaPanel(clip.chroma) { value -> viewModel.updateSelected { it.copy(chroma = value) } }
            "efek" -> EffectsPanel(clip.effects) { effects -> viewModel.updateSelected { it.copy(effects = effects) } }
            "transisi" -> TransitionPanel(
                clip = clip,
                onSetTransitionIn = { viewModel.setTransitionIn(track.id, clip.id, it) },
                onSetTransitionOut = { viewModel.setTransitionOut(track.id, clip.id, it) },
            )
            else -> Column(
                modifier = Modifier.padding(horizontal = 10.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                CutCapsule(viewModel, viewModel.canCut(clip))
                for (row in tools.chunked(COLUMNS)) {
                    Row(horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                        for (tool in row) {
                            Segment(
                                tool.icon,
                                tool.label,
                                tool.enabled,
                                Modifier.weight(1f).clip(RoundedCornerShape(12.dp))
                                    .background(MaterialTheme.colorScheme.surfaceVariant),
                                onClick = tool.onClick,
                            )
                        }
                        repeat(COLUMNS - row.size) { Spacer(Modifier.weight(1f)) }
                    }
                }
            }
        }
    }
}

/** Tiga cara memotong dalam satu kapsul. */
@Composable
private fun CutCapsule(viewModel: EditorViewModel, enabled: Boolean) {
    Row(
        modifier = Modifier.fillMaxWidth().clip(CircleShape).background(MaterialTheme.colorScheme.surfaceVariant),
    ) {
        Segment(Icons.Filled.FirstPage, "Potong kiri", enabled, Modifier.weight(1f), Accent) { viewModel.cutLeft() }
        Segment(Icons.Filled.ContentCut, "Belah", enabled, Modifier.weight(1f), Accent) { viewModel.splitAtPlayhead() }
        Segment(Icons.Filled.LastPage, "Potong kanan", enabled, Modifier.weight(1f), Accent) { viewModel.cutRight() }
    }
}

@Composable
private fun Segment(
    icon: ImageVector,
    label: String,
    enabled: Boolean,
    modifier: Modifier,
    iconColor: Color = MaterialTheme.colorScheme.onSurface,
    onClick: () -> Unit,
) {
    val color = if (enabled) MaterialTheme.colorScheme.onSurface else Color.Gray
    Row(
        modifier = modifier.clickable(enabled = enabled, onClick = onClick).height(40.dp),
        horizontalArrangement = Arrangement.Center,
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Icon(icon, contentDescription = null, tint = if (enabled) iconColor else color, modifier = Modifier.size(16.dp))
        Spacer(Modifier.width(4.dp))
        Text(label, style = MaterialTheme.typography.labelSmall, color = color, maxLines = 1)
    }
}

/** Satu tombol + yang membuka pilihan: media, teks, atau rekam suara. */
@Composable
fun AddMenu(onMedia: () -> Unit, onText: () -> Unit, onShape: () -> Unit, onDraw: () -> Unit, onPen: () -> Unit, onRecord: () -> Unit, modifier: Modifier = Modifier) {
    var open by remember { mutableStateOf(false) }
    Box(modifier = modifier) {
        Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
            if (open) {
                // Dua kolom supaya tetap muat saat timeline sedang pendek.
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.Bottom) {
                    Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        AddOption(Icons.Filled.Mic, "Rekam suara") { open = false; onRecord() }
                        AddOption(Icons.Filled.Brush, "Gambar") { open = false; onDraw() }
                        AddOption(Icons.Filled.Create, "Pen") { open = false; onPen() }
                    }
                    Column(horizontalAlignment = Alignment.End, verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        AddOption(Icons.Filled.Category, "Bentuk") { open = false; onShape() }
                        AddOption(Icons.Filled.TextFields, "Teks") { open = false; onText() }
                        AddOption(Icons.Filled.Image, "Media") { open = false; onMedia() }
                    }
                }
            }
            FloatingActionButton(onClick = { open = !open }) {
                Icon(if (open) Icons.Filled.Close else Icons.Filled.Add, contentDescription = "Tambah")
            }
        }
    }
}

@Composable
private fun AddOption(icon: ImageVector, label: String, onClick: () -> Unit) {
    ExtendedFloatingActionButton(onClick = onClick, modifier = Modifier.height(40.dp)) {
        Icon(icon, contentDescription = null, modifier = Modifier.size(18.dp))
        Spacer(Modifier.width(8.dp))
        Text(label, style = MaterialTheme.typography.labelMedium)
    }
}
