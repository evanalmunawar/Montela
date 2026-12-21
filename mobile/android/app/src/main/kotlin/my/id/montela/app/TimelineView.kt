package my.id.montela.app

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.ZoomIn
import androidx.compose.material.icons.filled.ZoomOut
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/**
 * Timeline horizontal: tiap [UiTrack] jadi satu baris, tiap [UiClip] jadi
 * balok yang bisa di-tap (pilih), di-drag (geser posisi), dan di-trim dari
 * KEDUA ujungnya (kiri = ubah `source_in` + posisi, kanan = ubah durasi) --
 * mirror fungsional `Timeline.tsx` web, tapi masih tanpa snapping/grouping/
 * multi-select (lihat `bulkSelect.ts`/`groupClips.ts` web, belum di-port).
 *
 * Zoom timeline (pinch 2 jari di area timeline, atau tombol +/- di toolbar
 * atas) MENGUBAH `pixelsPerSecond` -- sebelumnya skala ini tetap (60f) dan
 * clip pendek (mis. gambar 1 detik) nyaris tidak bisa di-trim presisi karena
 * lebarnya cuma puluhan pixel; sekarang bisa diperbesar sampai per-frame
 * lebih terlihat jelas untuk clip pendek, atau diperkecil untuk melihat
 * seluruh timeline panjang sekaligus.
 */
private val TRACK_HEIGHT = 56.dp
private val TRIM_HANDLE_WIDTH = 20.dp
private val RULER_HEIGHT = 24.dp
private const val MIN_PIXELS_PER_SECOND = 10f
private const val MAX_PIXELS_PER_SECOND = 400f
private const val DEFAULT_PIXELS_PER_SECOND = 60f

@Composable
fun TimelineView(
    tracks: List<UiTrack>,
    selectedClipId: String?,
    playheadUs: Long,
    durationUs: Long,
    onSelectClip: (String?) -> Unit,
    onMoveClip: (trackId: String, clipId: String, newStartAtUs: Long) -> Unit,
    onTrimClip: (trackId: String, clipId: String, newStartAtUs: Long, newDurationUs: Long, newSourceInUs: Long) -> Unit,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val scrollState = rememberScrollState()
    val density = androidx.compose.ui.platform.LocalDensity.current
    var pixelsPerSecond by remember { mutableFloatStateOf(DEFAULT_PIXELS_PER_SECOND) }

    val pixelsPerUs = pixelsPerSecond / 1_000_000f
    fun usToDp(us: Long): Dp = with(density) { (us * pixelsPerUs).toDp() }
    fun dpPxToUs(px: Float): Long = (px / pixelsPerUs).roundToLong()

    // Lebar total timeline minimal 10 detik (pada zoom saat ini) supaya
    // tetap ada ruang drag walau timeline masih kosong/pendek.
    val totalWidth = usToDp(maxOf(durationUs + 3_000_000L, 10_000_000L))

    Column(modifier = modifier.fillMaxWidth()) {
        Row(
            modifier = Modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.End,
        ) {
            IconButton(onClick = {
                pixelsPerSecond = (pixelsPerSecond / 1.5f).coerceAtLeast(MIN_PIXELS_PER_SECOND)
            }) {
                Icon(Icons.Filled.ZoomOut, contentDescription = "Perkecil timeline")
            }
            IconButton(onClick = {
                pixelsPerSecond = (pixelsPerSecond * 1.5f).coerceAtMost(MAX_PIXELS_PER_SECOND)
            }) {
                Icon(Icons.Filled.ZoomIn, contentDescription = "Perbesar timeline")
            }
        }

        Box(
            modifier = Modifier
                .fillMaxWidth()
                .horizontalScroll(scrollState)
                .pointerInput(Unit) {
                    // Pinch 2 jari untuk zoom -- `detectTransformGestures` juga
                    // melaporkan pan/rotate, tapi di sini cuma `zoom` yang dipakai
                    // (pan horizontal sudah ditangani `horizontalScroll` di atas).
                    detectTransformGestures { _, _, zoom, _ ->
                        if (zoom != 1f) {
                            pixelsPerSecond = (pixelsPerSecond * zoom)
                                .coerceIn(MIN_PIXELS_PER_SECOND, MAX_PIXELS_PER_SECOND)
                        }
                    }
                },
        ) {
            Box(modifier = Modifier.width(totalWidth)) {
                Column {
                    TimeRuler(durationUs = durationUs, usToDp = ::usToDp, dpPxToUs = ::dpPxToUs, onSeek = onSeek)

                    Column(
                        modifier = Modifier
                            .pointerInput(durationUs, pixelsPerSecond) {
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
                }

                // Playhead: garis vertikal di atas semua track (termasuk ruler),
                // posisinya mengikuti playheadUs.
                Box(
                    modifier = Modifier
                        .offset(x = usToDp(playheadUs))
                        .width(2.dp)
                        .height(RULER_HEIGHT + TRACK_HEIGHT * maxOf(tracks.size, 1))
                        .background(MaterialTheme.colorScheme.error),
                )
            }
        }
    }
}

/** Penggaris waktu di atas track -- tanda tiap detik (atau tiap 5 detik kalau
 * zoom cukup kecil supaya label tidak bertumpuk), tap untuk seek langsung
 * seperti area timeline di bawahnya. */
@Composable
private fun TimeRuler(
    durationUs: Long,
    usToDp: (Long) -> Dp,
    dpPxToUs: (Float) -> Long,
    onSeek: (Long) -> Unit,
) {
    val totalSeconds = (maxOf(durationUs, 10_000_000L) / 1_000_000L).toInt() + 1
    // Interval label: 1 detik kalau ada ruang, else 5 detik -- dicek dari
    // lebar 1 detik dalam dp saat ini (lihat usToDp(1_000_000)).
    val oneSecondDp = usToDp(1_000_000L)
    val stepSeconds = if (oneSecondDp.value >= 28f) 1 else 5

    Box(
        modifier = Modifier
            .fillMaxWidth()
            .height(RULER_HEIGHT)
            .pointerInput(durationUs, oneSecondDp) {
                detectTapGestures { offset -> onSeek(dpPxToUs(offset.x)) }
            },
    ) {
        var s = 0
        while (s <= totalSeconds) {
            val minutes = s / 60
            val secs = s % 60
            Text(
                text = "%d:%02d".format(minutes, secs),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.offset(x = usToDp(s * 1_000_000L)),
            )
            s += stepSeconds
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
    onTrimClip: (trackId: String, clipId: String, newStartAtUs: Long, newDurationUs: Long, newSourceInUs: Long) -> Unit,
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
                onTrimRight = { deltaUs ->
                    val newDuration = (clip.durationUs + deltaUs).coerceAtLeast(100_000L)
                    onTrimClip(track.id, clip.id, clip.startAtUs, newDuration, clip.sourceInUs)
                },
                onTrimLeft = { deltaUs ->
                    // Geser tepi KIRI: posisi mulai & `source_in` maju bersamaan,
                    // durasi berkurang sebesar deltaUs -- materi yang "terpotong"
                    // di awal clip, bukan menggeser seluruh clip (beda dari
                    // [onMove]). Dibatasi supaya durasi tidak <= 0 dan source_in
                    // tidak negatif (tidak bisa "mundur" dari awal source asli).
                    val clamped = deltaUs.coerceIn(-clip.sourceInUs, clip.durationUs - 100_000L)
                    val newStart = clip.startAtUs + clamped
                    val newDuration = clip.durationUs - clamped
                    val newSourceIn = clip.sourceInUs + clamped
                    onTrimClip(track.id, clip.id, newStart.coerceAtLeast(0L), newDuration, newSourceIn.coerceAtLeast(0L))
                },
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
    onTrimRight: (deltaUs: Long) -> Unit,
    onTrimLeft: (deltaUs: Long) -> Unit,
) {
    val clipColor = when (track.kind) {
        MediaKind.AUDIO -> Color(0xFF4A7C59)
        MediaKind.IMAGE -> Color(0xFF5B6FA8)
        MediaKind.VIDEO -> Color(0xFF3D5A80)
    }
    val borderColor = if (isSelected) MaterialTheme.colorScheme.primary else Color.Transparent
    val clipWidthDp = usToDp(clip.durationUs)
    // Handle trim disusutkan (bukan disembunyikan) untuk clip yang lebih
    // sempit dari 2x lebar handle, supaya keduanya tidak saling tumpang
    // tindih dan tetap bisa disentuh pada clip pendek di zoom rendah.
    val handleWidth = if (clipWidthDp < TRIM_HANDLE_WIDTH * 2) clipWidthDp / 2 else TRIM_HANDLE_WIDTH

    Box(
        modifier = Modifier
            .offset(x = usToDp(clip.startAtUs))
            .width(clipWidthDp)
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
            modifier = Modifier.padding(start = TRIM_HANDLE_WIDTH + 2.dp),
            style = MaterialTheme.typography.labelSmall,
            color = Color.White,
            maxLines = 1,
        )

        // Handle trim kiri -- drag mengubah `source_in` + posisi mulai
        // bersamaan (lihat [onTrimLeft]), bukan cuma durasi seperti kanan.
        Box(
            modifier = Modifier
                .align(Alignment.CenterStart)
                .width(handleWidth)
                .height(TRACK_HEIGHT - 8.dp)
                .background(Color.White.copy(alpha = 0.35f))
                .pointerInput(clip.id) {
                    detectDragGestures { change, dragAmount ->
                        change.consume()
                        onTrimLeft(dpPxToUs(dragAmount.x))
                    }
                },
        )

        // Handle trim kanan -- drag horizontal mengubah durasi saja.
        Box(
            modifier = Modifier
                .align(Alignment.CenterEnd)
                .width(handleWidth)
                .height(TRACK_HEIGHT - 8.dp)
                .background(Color.White.copy(alpha = 0.35f))
                .pointerInput(clip.id) {
                    detectDragGestures { change, dragAmount ->
                        change.consume()
                        onTrimRight(dpPxToUs(dragAmount.x))
                    }
                },
        )
    }
}
