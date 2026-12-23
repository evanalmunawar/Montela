package my.id.montela.app

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.detectTransformGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.IntOffset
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
import kotlin.math.abs
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/**
 * Timeline horizontal: tiap [UiTrack] jadi satu baris, tiap [UiClip] jadi
 * balok yang bisa di-tap (pilih), di-drag (geser posisi), dan di-trim dari
 * KEDUA ujungnya (kiri = ubah `source_in` + posisi, kanan = ubah durasi) --
 * mirror fungsional `Timeline.tsx` web, tapi masih tanpa snapping/grouping/
 * multi-select (lihat `bulkSelect.ts`/`groupClips.ts` web, belum di-port).
 *
 * Playhead tetap di tengah; geser = scrub, pinch = zoom. Hanya clip terpilih
 * yang bisa digeser/trim.
 */
private val SNAP_DISTANCE = 8.dp
private val TRACK_HEIGHT = 48.dp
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
    onMoveClip: (trackId: String, clipId: String, newStartAtUs: Long, snapUs: Long) -> Unit,
    onTrimClip: (trackId: String, clipId: String, newStartAtUs: Long, newDurationUs: Long, newSourceInUs: Long) -> Unit,
    onSeek: (Long) -> Unit,
    modifier: Modifier = Modifier,
) {
    val density = LocalDensity.current
    var pixelsPerSecond by remember { mutableFloatStateOf(DEFAULT_PIXELS_PER_SECOND) }
    val playhead by rememberUpdatedState(playheadUs)
    val seek by rememberUpdatedState(onSeek)

    fun usToPx(us: Long): Float = us * pixelsPerSecond / 1_000_000f
    fun usToDp(us: Long): Dp = with(density) { usToPx(us).toDp() }
    fun pxToUs(px: Float): Long = (px * 1_000_000f / pixelsPerSecond).roundToLong()

    val haptic = LocalHapticFeedback.current
    val tracksNow by rememberUpdatedState(tracks)
    val durationNow by rememberUpdatedState(durationUs)
    val scrub = remember { Scrub() }

    // Magnet playhead: nempel ke awal/akhir klip. Posisi jari (raw) disimpan
    // terpisah supaya bisa lepas lagi kalau digeser terus.
    fun scrubBy(deltaPx: Float, snapPx: Float) {
        if (scrub.shown < 0L) {
            scrub.raw = playhead
            scrub.shown = playhead
        }
        scrub.raw = (scrub.raw - pxToUs(deltaPx)).coerceIn(0L, durationNow.coerceAtLeast(0L))
        val edge = tracksNow.asSequence()
            .flatMap { it.clips.asSequence() }
            .flatMap { sequenceOf(it.startAtUs, it.startAtUs + it.durationUs) }
            .minByOrNull { abs(it - scrub.raw) }
            ?.takeIf { abs(it - scrub.raw) <= pxToUs(snapPx) }
        val target = edge ?: scrub.raw
        if (edge != null && edge != scrub.shown) haptic.performHapticFeedback(HapticFeedbackType.LongPress)
        scrub.shown = target
        seek(target)
    }

    // Playhead diam di tengah; isi timeline yang bergeser. Geser = scrub, pinch = zoom.
    BoxWithConstraints(
        modifier = modifier
            .clipToBounds()
            .pointerInput(Unit) {
                awaitEachGesture {
                    awaitFirstDown(requireUnconsumed = false)
                    scrub.shown = -1L
                }
            }
            .pointerInput(Unit) {
                detectTransformGestures { _, pan, zoom, _ ->
                    pixelsPerSecond = (pixelsPerSecond * zoom)
                        .coerceIn(MIN_PIXELS_PER_SECOND, MAX_PIXELS_PER_SECOND)
                    if (pan.x != 0f) scrubBy(pan.x, SNAP_DISTANCE.toPx())
                }
            }
            .pointerInput(Unit) { detectTapGestures { onSelectClip(null) } },
    ) {
        val center = constraints.maxWidth / 2
        fun screenX(us: Long): Int = center + usToPx(us - playheadUs).roundToInt()

        // Penggaris: hanya label yang terlihat di layar.
        val stepSeconds = if (pixelsPerSecond >= 40f) 1L else 5L
        val halfSpanUs = pxToUs(center.toFloat())
        var s = ((playheadUs - halfSpanUs).coerceAtLeast(0L) / 1_000_000L / stepSeconds) * stepSeconds
        while (s * 1_000_000L <= playheadUs + halfSpanUs) {
            val x = screenX(s * 1_000_000L)
            Text(
                text = "%d:%02d".format(s / 60, s % 60),
                style = MaterialTheme.typography.labelSmall,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
                modifier = Modifier.offset { IntOffset(x, 0) },
            )
            s += stepSeconds
        }

        Column(modifier = Modifier.padding(top = RULER_HEIGHT)) {
            if (tracks.isEmpty()) {
                Text(
                    "Tambahkan media dari toolbar di bawah",
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.fillMaxWidth().padding(16.dp),
                    textAlign = TextAlign.Center,
                )
            }
            for (track in tracks) {
                TrackRow(track, selectedClipId, ::screenX, ::usToDp, ::pxToUs, onSelectClip, onMoveClip, onTrimClip)
            }
        }

        Box(
            modifier = Modifier
                .align(Alignment.TopCenter)
                .width(1.5.dp)
                .fillMaxHeight()
                .background(Color(0xFFFF3B30)),
        )
    }
}

private class Scrub {
    var raw = 0L
    /** Posisi terakhir yang dikirim; -1 = gestur baru. */
    var shown = -1L
}

@Composable
private fun TrackRow(
    track: UiTrack,
    selectedClipId: String?,
    screenX: (Long) -> Int,
    usToDp: (Long) -> Dp,
    dpPxToUs: (Float) -> Long,
    onSelectClip: (String?) -> Unit,
    onMoveClip: (trackId: String, clipId: String, newStartAtUs: Long, snapUs: Long) -> Unit,
    onTrimClip: (trackId: String, clipId: String, newStartAtUs: Long, newDurationUs: Long, newSourceInUs: Long) -> Unit,
) {
    val snapPx = with(LocalDensity.current) { SNAP_DISTANCE.toPx() }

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
                x = screenX(clip.startAtUs),
                usToDp = usToDp,
                dpPxToUs = dpPxToUs,
                onSelect = { onSelectClip(clip.id) },
                onMove = { startUs -> onMoveClip(track.id, clip.id, startUs, dpPxToUs(snapPx)) },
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
    x: Int,
    usToDp: (Long) -> Dp,
    dpPxToUs: (Float) -> Long,
    onSelect: () -> Unit,
    onMove: (startUs: Long) -> Unit,
    onTrimRight: (deltaUs: Long) -> Unit,
    onTrimLeft: (deltaUs: Long) -> Unit,
) {
    // pointerInput tidak di-restart tiap recomposition: baca nilai terbaru.
    val move by rememberUpdatedState(onMove)
    val trimLeft by rememberUpdatedState(onTrimLeft)
    val trimRight by rememberUpdatedState(onTrimRight)
    val toUs by rememberUpdatedState(dpPxToUs)
    val select by rememberUpdatedState(onSelect)
    val startNow by rememberUpdatedState(clip.startAtUs)

    val clipColor = when (track.kind) {
        MediaKind.AUDIO -> Color(0xFF4A7C59)
        MediaKind.IMAGE -> Color(0xFF5B6FA8)
        MediaKind.VIDEO -> Color(0xFF3D5A80)
        MediaKind.TEXT -> Color(0xFF8B5CF6)
    }
    val borderColor = if (isSelected) MaterialTheme.colorScheme.primary else Color.Transparent
    val clipWidthDp = usToDp(clip.durationUs)
    // Handle trim disusutkan (bukan disembunyikan) untuk clip yang lebih
    // sempit dari 2x lebar handle, supaya keduanya tidak saling tumpang
    // tindih dan tetap bisa disentuh pada clip pendek di zoom rendah.
    val handleWidth = if (clipWidthDp < TRIM_HANDLE_WIDTH * 2) clipWidthDp / 2 else TRIM_HANDLE_WIDTH

    Box(
        modifier = Modifier
            .offset { IntOffset(x, 0) }
            .wrapContentWidth(Alignment.Start, unbounded = true)
            .width(clipWidthDp)
            .height(TRACK_HEIGHT - 8.dp)
            .clip(androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
            .background(clipColor)
            .border(2.dp, borderColor, androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
            .pointerInput(clip.id) {
                detectTapGestures(onTap = { select() })
            }
            // Hanya clip terpilih yang bisa digeser; selain itu drag = scrub timeline.
            .then(
                if (isSelected) {
                    Modifier.pointerInput(clip.id) {
                        // Posisi yang diminta jari diakumulasi terpisah, supaya
                        // klip bisa dilepas lagi dari magnet.
                        var target = 0L
                        detectDragGestures(onDragStart = { target = startNow }) { change, dragAmount ->
                            change.consume()
                            target += toUs(dragAmount.x)
                            move(target)
                        }
                    }
                } else {
                    Modifier
                },
            ),
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(
            text = clip.text?.content ?: if (track.kind == MediaKind.AUDIO) "Audio" else "Klip",
            modifier = Modifier.padding(start = TRIM_HANDLE_WIDTH + 2.dp),
            style = MaterialTheme.typography.labelSmall,
            color = Color.White,
            maxLines = 1,
        )

        if (!isSelected) return@Box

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
                        trimLeft(toUs(dragAmount.x))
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
                        trimRight(toUs(dragAmount.x))
                    }
                },
        )
    }
}
