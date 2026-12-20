package my.id.montela.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.roundToLong

/**
 * Timeline horizontal: tiap [UiTrack] jadi satu baris, tiap [UiClip] jadi
 * balok yang bisa di-tap (pilih), di-drag (geser posisi), dan di-drag handle
 * kanannya (trim durasi) -- mirror fungsional `Timeline.tsx` web (drag &
 * drop clip di canvas timeline), tapi jauh lebih sederhana: tidak ada
 * snapping ke clip lain, grouping, atau multi-select (lihat
 * `bulkSelect.ts`/`groupClips.ts` web untuk fitur itu, belum di-port).
 *
 * Skala waktu->pixel TETAP (microseconds per dp) supaya implementasi gesture
 * drag sederhana (delta pixel * pixelsPerUs langsung jadi delta waktu),
 * tidak ada zoom timeline dulu di versi ini.
 */
private const val PIXELS_PER_SECOND = 60f
private val TRACK_HEIGHT = 56.dp
private val TRIM_HANDLE_WIDTH = 16.dp

@Composable
fun TimelineView(
    tracks: List<UiTrack>,
    selectedClipId: String?,
    playheadUs: Long,
    durationUs: Long,
    onSelectClip: (String?) -> Unit,
    onMoveClip: (trackId: String, clipId: String, newStartAtUs: Long) -> Unit,
    onTrimClip: (trackId: String, clipId: String, newDurationUs: Long) -> Unit,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val scrollState = rememberScrollState()
    val density = androidx.compose.ui.platform.LocalDensity.current
    val pixelsPerUs = remember { (PIXELS_PER_SECOND / 1_000_000f) }

    fun usToDp(us: Long): Dp = with(density) { (us * pixelsPerUs).toDp() }
    fun dpPxToUs(px: Float): Long = (px / pixelsPerUs).roundToLong()

    // Lebar total timeline minimal 10 detik supaya tetap ada ruang drag
    // walau timeline masih kosong/pendek.
    val totalWidth = usToDp(maxOf(durationUs + 3_000_000L, 10_000_000L))

    Column(modifier = modifier.fillMaxWidth()) {
        Box(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(scrollState),
        ) {
            Box(modifier = Modifier.width(totalWidth)) {
                Column(
                    modifier = Modifier
                        .pointerInput(durationUs) {
                            detectTapGestures { offset ->
                                onSeek(dpPxToUs(offset.x))
                            }
                        },
                ) {
                    if (tracks.isEmpty()) {
                        Box(
                            modifier = Modifier
                                .fillMaxWidth()
                                .height(TRACK_HEIGHT)
                                .padding(4.dp)
                                .background(MaterialTheme.colorScheme.surfaceVariant, androidx.compose.foundation.shape.RoundedCornerShape(8.dp)),
                            contentAlignment = Alignment.Center,
                        ) {
                            Text("Import media untuk mulai menyusun timeline", style = MaterialTheme.typography.bodySmall)
                        }
                    }
                    for (track in tracks) {
                        TrackRow(
                            track = track,
                            selectedClipId = selectedClipId,
                            usToDp = ::usToDp,
                            dpPxToUs = ::dpPxToUs,
                            onSelectClip = onSelectClip,
                            onMoveClip = onMoveClip,
                            onTrimClip = onTrimClip,
                        )
                    }
                }

                // Playhead: garis vertikal di atas semua track, posisinya
                // mengikuti playheadUs.
                Box(
                    modifier = Modifier
                        .offset(x = usToDp(playheadUs))
                        .width(2.dp)
                        .height(TRACK_HEIGHT * maxOf(tracks.size, 1))
                        .background(MaterialTheme.colorScheme.error),
                )
            }
        }
    }
}

@Composable
private fun TrackRow(
    track: UiTrack,
    selectedClipId: String?,
    usToDp: (Long) -> Dp,
    dpPxToUs: (Float) -> Long,
    onSelectClip: (String?) -> Unit,
    onMoveClip: (trackId: String, clipId: String, newStartAtUs: Long) -> Unit,
    onTrimClip: (trackId: String, clipId: String, newDurationUs: Long) -> Unit,
) {
    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(TRACK_HEIGHT)
            .padding(vertical = 4.dp)
            .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.3f)),
    ) {
        for (clip in track.clips) {
            ClipBlock(
                track = track,
                clip = clip,
                isSelected = clip.id == selectedClipId,
                usToDp = usToDp,
                dpPxToUs = dpPxToUs,
                onSelect = { onSelectClip(clip.id) },
                onMove = { deltaUs -> onMoveClip(track.id, clip.id, clip.startAtUs + deltaUs) },
                onTrim = { deltaUs -> onTrimClip(track.id, clip.id, clip.durationUs + deltaUs) },
            )
        }
    }
}

@Composable
private fun ClipBlock(
    track: UiTrack,
    clip: UiClip,
    isSelected: Boolean,
    usToDp: (Long) -> Dp,
    dpPxToUs: (Float) -> Long,
    onSelect: () -> Unit,
    onMove: (deltaUs: Long) -> Unit,
    onTrim: (deltaUs: Long) -> Unit,
) {
    val clipColor = when (track.kind) {
        MediaKind.AUDIO -> Color(0xFF4A7C59)
        MediaKind.IMAGE -> Color(0xFF5B6FA8)
        MediaKind.VIDEO -> Color(0xFF3D5A80)
    }
    val borderColor = if (isSelected) MaterialTheme.colorScheme.primary else Color.Transparent

    Box(
        modifier = Modifier
            .offset(x = usToDp(clip.startAtUs))
            .width(usToDp(clip.durationUs))
            .height(TRACK_HEIGHT - 8.dp)
            .clip(androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
            .background(clipColor)
            .border(2.dp, borderColor, androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
            .pointerInput(clip.id) {
                detectTapGestures(onTap = { onSelect() })
            }
            .pointerInput(clip.id) {
                detectDragGestures(
                    onDragStart = { onSelect() },
                    onDrag = { change, dragAmount ->
                        change.consume()
                        onMove(dpPxToUs(dragAmount.x))
                    },
                )
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(
            text = clip.id.removePrefix("clip-").take(6),
            modifier = Modifier.padding(start = 6.dp),
            style = MaterialTheme.typography.labelSmall,
            color = Color.White,
            maxLines = 1,
        )

        // Handle trim di ujung kanan clip -- drag horizontal mengubah durasi
        // (bukan posisi), lebih mudah disentuh (16dp) daripada mengandalkan
        // presisi pixel di tepi balok yang sama dengan area drag-geser.
        Box(
            modifier = Modifier
                .align(Alignment.CenterEnd)
                .width(TRIM_HANDLE_WIDTH)
                .height(TRACK_HEIGHT - 8.dp)
                .background(Color.White.copy(alpha = 0.25f))
                .pointerInput(clip.id) {
                    detectDragGestures { change, dragAmount ->
                        change.consume()
                        onTrim(dpPxToUs(dragAmount.x))
                    }
                },
        )
    }
}
