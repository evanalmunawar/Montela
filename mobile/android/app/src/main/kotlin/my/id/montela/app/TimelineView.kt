package my.id.montela.app

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.ui.graphics.Path
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.ui.zIndex
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.foundation.border
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.size
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material3.Icon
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
import androidx.compose.ui.draw.rotate
import androidx.compose.foundation.layout.size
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
    markers: List<Long>,
    onToggleMarker: () -> Unit,
    markedIds: Set<String>,
    onMark: (String) -> Unit,
    onMoveMarked: (clipId: String, newStartAtUs: Long, snapUs: Long) -> Unit,
    playheadUs: Long,
    durationUs: Long,
    onSelectClip: (String?) -> Unit,
    onMoveClip: (trackId: String, clipId: String, newStartAtUs: Long, snapUs: Long) -> Unit,
    onTrimClip: (trackId: String, clipId: String, left: Boolean, edgeUs: Long, snapUs: Long) -> Unit,
    onMoveRows: (clipId: String, rows: Int) -> Unit,
    onMoveTrack: (trackId: String, rows: Int) -> Unit,
    onGestureEnd: () -> Unit,
    snapGuideUs: Long?,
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
    val markersNow by rememberUpdatedState(markers)
    val durationNow by rememberUpdatedState(durationUs)
    val scrub = remember { Scrub() }
    val scroll = rememberScrollState()
    LaunchedEffect(snapGuideUs) {
        if (snapGuideUs != null) haptic.performHapticFeedback(HapticFeedbackType.LongPress)
    }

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
            .plus(markersNow.asSequence())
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
                    if (pan.y != 0f) scroll.dispatchRawDelta(-pan.y)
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

        Column(modifier = Modifier.padding(top = RULER_HEIGHT).verticalScroll(scroll, enabled = false)) {
            if (tracks.isEmpty()) {
                Text(
                    "Tambahkan media dari toolbar di bawah",
                    style = MaterialTheme.typography.bodySmall,
                    modifier = Modifier.fillMaxWidth().padding(16.dp),
                    textAlign = TextAlign.Center,
                )
            }
            for (track in displayTracks(tracks)) {
                key(track.id) {
                    // Tombol ≡ hanya berguna kalau ada baris lain yang bisa ditukar.
                    val audio = track.kind == MediaKind.AUDIO
                    val movable = tracks.count { (it.kind == MediaKind.AUDIO) == audio } > 1
                    TrackRow(
                        track, selectedClipId, ::screenX, ::usToDp, ::pxToUs, onSelectClip, onMoveClip, onTrimClip,
                        onMoveRows, onGestureEnd,
                        onMoveTrack = if (movable) { rows -> onMoveTrack(track.id, rows) } else null,
                        markedIds = markedIds,
                        onMark = onMark,
                        onMoveMarked = onMoveMarked,
                        playheadUs = playheadUs,
                    )
                }
            }
            // Ruang supaya baris terbawah bisa digulir ke atas tombol tambah.
            Spacer(Modifier.height(80.dp))
        }

        // Penanda beat: titik di penggaris dan garis tipis.
        val markerColor = Color(0xFFFF9F0A)
        for (marker in markers) {
            val x = screenX(marker)
            if (x < 0 || x > constraints.maxWidth) continue
            Box(Modifier.offset { IntOffset(x, 0) }.padding(top = RULER_HEIGHT).width(1.dp).fillMaxHeight().background(markerColor.copy(alpha = 0.35f)))
            Box(
                Modifier.offset { IntOffset(x - 4.dp.roundToPx(), RULER_HEIGHT.roundToPx() - 8.dp.roundToPx()) }
                    .size(8.dp).rotate(45f).background(markerColor),
            )
        }
        // Tombol penanda menempel di kiri atas.
        Box(
            modifier = Modifier
                .align(Alignment.TopStart)
                .background(MaterialTheme.colorScheme.surfaceVariant, RoundedCornerShape(bottomEnd = 10.dp))
                .clickable(onClick = onToggleMarker)
                .padding(horizontal = 10.dp, vertical = 4.dp),
        ) {
            Text("+ beat", style = MaterialTheme.typography.labelSmall, color = markerColor)
        }

        // Garis bantu magnet.
        if (snapGuideUs != null) {
            val x = screenX(snapGuideUs)
            Box(Modifier.offset { IntOffset(x, 0) }.width(1.dp).fillMaxHeight().background(Color(0xFFFFCC00)))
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
    onTrimClip: (trackId: String, clipId: String, left: Boolean, edgeUs: Long, snapUs: Long) -> Unit,
    onMoveRows: (clipId: String, rows: Int) -> Unit,
    onGestureEnd: () -> Unit,
    onMoveTrack: ((rows: Int) -> Unit)?,
    markedIds: Set<String>,
    onMark: (String) -> Unit,
    onMoveMarked: (clipId: String, newStartAtUs: Long, snapUs: Long) -> Unit,
    playheadUs: Long,
) {
    val rowHeightPx = with(LocalDensity.current) { TRACK_HEIGHT.toPx() }
    val moveTrack by rememberUpdatedState(onMoveTrack)
    var rowLift by remember { mutableFloatStateOf(0f) }
    val snapPx = with(LocalDensity.current) { SNAP_DISTANCE.toPx() }

    // Baris yang klipnya sedang diseret digambar paling depan.
    var dragging by remember { mutableStateOf(false) }
    val haptic = LocalHapticFeedback.current

    Box(
        modifier = Modifier
            .offset { IntOffset(0, rowLift.roundToInt()) }
            .zIndex(if (dragging || rowLift != 0f) 1f else 0f)
            .fillMaxWidth()
            .height(TRACK_HEIGHT)
            .padding(vertical = 4.dp)
            .background(MaterialTheme.colorScheme.surfaceVariant.copy(alpha = 0.3f)),
    ) {
        for (clip in track.clips) {
            val marked = clip.id in markedIds
            ClipBlock(
                track = track,
                clip = clip,
                isSelected = clip.id == selectedClipId,
                x = screenX(clip.startAtUs),
                usToDp = usToDp,
                dpPxToUs = dpPxToUs,
                onSelect = { onSelectClip(clip.id) },
                marked = marked,
                onMove = { startUs ->
                    if (marked) onMoveMarked(clip.id, startUs, dpPxToUs(snapPx))
                    else onMoveClip(track.id, clip.id, startUs, dpPxToUs(snapPx))
                },
                onTrim = { left, edgeUs -> onTrimClip(track.id, clip.id, left, edgeUs, dpPxToUs(snapPx)) },
                onDragging = { dragging = it },
                // Rombongan hanya digeser menyamping.
                onMoveRows = { rows -> if (!marked) onMoveRows(clip.id, rows) },
                onGestureEnd = onGestureEnd,
            )
        }
        // Penanda di tepi kiri: untuk klip di bawah playhead, atau yang terdekat.
        fun distance(clip: UiClip) = when {
            playheadUs < clip.startAtUs -> clip.startAtUs - playheadUs
            playheadUs >= clip.startAtUs + clip.durationUs -> playheadUs - clip.startAtUs - clip.durationUs + 1
            else -> 0L
        }
        track.clips.minByOrNull { distance(it) }?.let { target ->
            Bookmark(
                marked = target.id in markedIds || target.id == selectedClipId,
                onTap = { onSelectClip(target.id) },
                onLongPress = {
                    haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                    onMark(target.id)
                },
                modifier = Modifier.align(Alignment.CenterStart).zIndex(2f),
            )
        }
        if (onMoveTrack != null) {
            Box(
                modifier = Modifier
                    .align(Alignment.CenterEnd)
                    .zIndex(2f)
                    .width(36.dp)
                    .fillMaxHeight()
                    .background(MaterialTheme.colorScheme.surface.copy(alpha = 0.85f))
                    .pointerInput(Unit) {
                        fun finish(commit: Boolean) {
                            val rows = (rowLift / rowHeightPx).roundToInt()
                            rowLift = 0f
                            if (commit && rows != 0) moveTrack?.invoke(rows)
                        }
                        detectDragGestures(onDragEnd = { finish(true) }, onDragCancel = { finish(false) }) { change, drag ->
                            change.consume()
                            rowLift += drag.y
                        }
                    },
                contentAlignment = Alignment.Center,
            ) {
                Icon(Icons.Filled.Menu, contentDescription = "Naik/turunkan baris", modifier = Modifier.size(18.dp))
            }
        }
    }
}

/** Pita pembatas buku: ketuk memilih, tahan lama menandai untuk pilih banyak. */
@Composable
private fun Bookmark(marked: Boolean, onTap: () -> Unit, onLongPress: () -> Unit, modifier: Modifier) {
    val tap by rememberUpdatedState(onTap)
    val longPress by rememberUpdatedState(onLongPress)
    val color = if (marked) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outline
    Box(
        modifier = modifier
            .width(28.dp)
            .fillMaxHeight()
            .pointerInput(Unit) { detectTapGestures(onTap = { tap() }, onLongPress = { longPress() }) },
        contentAlignment = Alignment.CenterStart,
    ) {
        Canvas(Modifier.width(18.dp).height(26.dp)) {
            val ribbon = Path().apply {
                moveTo(0f, 0f)
                lineTo(size.width, 0f)
                lineTo(size.width * 0.65f, size.height / 2)
                lineTo(size.width, size.height)
                lineTo(0f, size.height)
                close()
            }
            drawPath(ribbon, color)
        }
    }
}

@Composable
private fun ClipBlock(
    track: UiTrack,
    clip: UiClip,
    isSelected: Boolean,
    marked: Boolean,
    x: Int,
    usToDp: (Long) -> Dp,
    dpPxToUs: (Float) -> Long,
    onSelect: () -> Unit,
    onMove: (startUs: Long) -> Unit,
    onTrim: (left: Boolean, edgeUs: Long) -> Unit,
    onDragging: (Boolean) -> Unit,
    onMoveRows: (Int) -> Unit,
    onGestureEnd: () -> Unit,
) {
    // pointerInput tidak di-restart tiap recomposition: baca nilai terbaru.
    val move by rememberUpdatedState(onMove)
    val trim by rememberUpdatedState(onTrim)
    val moveRows by rememberUpdatedState(onMoveRows)
    val gestureEnd by rememberUpdatedState(onGestureEnd)
    val dragging by rememberUpdatedState(onDragging)
    val endNow by rememberUpdatedState(clip.startAtUs + clip.durationUs)
    val rowHeightPx = with(LocalDensity.current) { TRACK_HEIGHT.toPx() }
    var lift by remember { mutableFloatStateOf(0f) }
    val haptic = LocalHapticFeedback.current
    val toUs by rememberUpdatedState(dpPxToUs)
    val select by rememberUpdatedState(onSelect)
    val startNow by rememberUpdatedState(clip.startAtUs)

    val clipColor = when (track.kind) {
        MediaKind.AUDIO -> Color(0xFF4A7C59)
        MediaKind.IMAGE -> Color(0xFF5B6FA8)
        MediaKind.VIDEO -> Color(0xFF3D5A80)
        MediaKind.TEXT -> Color(0xFF8B5CF6)
        MediaKind.SHAPE -> Color(0xFF3B82F6)
    }
    val borderColor = if (isSelected || marked) MaterialTheme.colorScheme.primary else Color.Transparent
    val clipWidthDp = usToDp(clip.durationUs)
    // Gagang trim berada di LUAR klip, supaya bagian dalam aman untuk menggeser.
    val handle = if (isSelected) TRIM_HANDLE_WIDTH else 0.dp
    val handlePx = with(LocalDensity.current) { handle.roundToPx() }

    Box(
        modifier = Modifier
            .zIndex(if (isSelected) 1f else 0f)
            .offset { IntOffset(x - handlePx, lift.roundToInt()) }
            .wrapContentWidth(Alignment.Start, unbounded = true)
            .width(clipWidthDp + handle * 2)
            .height(TRACK_HEIGHT - 8.dp),
    ) {
    Box(
        modifier = Modifier
            .padding(horizontal = handle)
            .width(clipWidthDp)
            .height(TRACK_HEIGHT - 8.dp)
            .clip(androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
            .background(clipColor)
            .border(2.dp, borderColor, androidx.compose.foundation.shape.RoundedCornerShape(6.dp))
            .pointerInput(clip.id) {
                detectTapGestures(onTap = { select() })
            }
            // Tahan lalu geser untuk memindah klip; geser biasa tetap scrub timeline.
            .pointerInput(clip.id) {
                        // Posisi yang diminta jari diakumulasi terpisah, supaya
                        // klip bisa dilepas lagi dari magnet.
                        var target = 0L
                        fun finish(commit: Boolean) {
                            val rows = (lift / rowHeightPx).roundToInt()
                            lift = 0f
                            dragging(false)
                            gestureEnd()
                            if (commit && rows != 0) moveRows(rows)
                        }
                        detectDragGesturesAfterLongPress(
                            onDragStart = {
                                haptic.performHapticFeedback(HapticFeedbackType.LongPress)
                                target = startNow
                                dragging(true)
                            },
                            onDragEnd = { finish(true) },
                            onDragCancel = { finish(false) },
                        ) { change, dragAmount ->
                            change.consume()
                            target += toUs(dragAmount.x)
                            // Klip ikut jari secara vertikal; pindah baris saat dilepas.
                            lift += dragAmount.y
                            move(target)
                        }
            },
        contentAlignment = Alignment.CenterStart,
    ) {
        Text(
            text = clip.text?.content?.replace('\n', ' ') ?: clip.shape?.name ?: if (track.kind == MediaKind.AUDIO) "Audio" else "Klip",
            modifier = Modifier.padding(start = 8.dp),
            style = MaterialTheme.typography.labelSmall,
            color = Color.White,
            maxLines = 1,
        )

        // Penanda animasi.
        for (key in clip.keys) {
            if (key.atUs !in 0L..clip.durationUs) continue
            Box(
                Modifier
                    .align(Alignment.BottomStart)
                    .offset(x = usToDp(key.atUs) - 4.dp, y = (-3).dp)
                    .size(8.dp)
                    .rotate(45f)
                    .background(Color(0xFFFFCC00)),
            )
        }
    }

        if (!isSelected) return@Box

        // Handle trim: posisi tepi yang diminta jari diakumulasi terpisah, supaya bisa lepas dari magnet.
        for (left in listOf(true, false)) {
            Box(
                modifier = Modifier
                    .align(if (left) Alignment.CenterStart else Alignment.CenterEnd)
                    .width(handle)
                    .height(TRACK_HEIGHT - 8.dp)
                    .background(MaterialTheme.colorScheme.primary, androidx.compose.foundation.shape.RoundedCornerShape(4.dp))
                    .pointerInput(clip.id) {
                        var edge = 0L
                        detectDragGestures(
                            onDragStart = { edge = if (left) startNow else endNow },
                            onDragEnd = { gestureEnd() },
                            onDragCancel = { gestureEnd() },
                        ) { change, dragAmount ->
                            change.consume()
                            edge += toUs(dragAmount.x)
                            trim(left, edge)
                        }
                    },
            )
        }
    }
}
