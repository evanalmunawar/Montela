package my.id.montela.app

/** Selisih yang masih dianggap menempel (pembulatan), dalam microseconds. */
private const val TOUCH_TOLERANCE_US = 1L

/**
 * Ganti [old] dengan [replacement] (kosong = hapus). Hanya rantai klip yang
 * menempel tepat di belakang [old] yang ikut maju; setelah ada celah, posisi
 * klip dibiarkan sesuai pengaturan user.
 */
fun replaceAndClose(clips: List<UiClip>, old: UiClip, replacement: List<UiClip>): List<UiClip> {
    val removed = old.durationUs - replacement.sumOf { it.durationUs }
    var chainEnd = old.startAtUs + old.durationUs
    val moved = mutableSetOf<String>()
    for (clip in clips.filter { it.id != old.id && it.startAtUs >= chainEnd }.sortedBy { it.startAtUs }) {
        if (clip.startAtUs - chainEnd > TOUCH_TOLERANCE_US) break
        moved += clip.id
        chainEnd = clip.startAtUs + clip.durationUs
    }
    return clips.flatMap {
        when {
            it.id == old.id -> replacement
            it.id in moved -> listOf(it.copy(startAtUs = it.startAtUs - removed))
            else -> listOf(it)
        }
    }
}

/** Geser ke belakang klip yang tertimpa klip sebelumnya (mis. sesudah diperlambat). */
fun pushOverlaps(clips: List<UiClip>): List<UiClip> {
    var free = 0L
    val moved = clips.sortedBy { it.startAtUs }.associate { clip ->
        val start = maxOf(clip.startAtUs, free)
        free = start + clip.durationUs
        clip.id to start
    }
    return clips.map { it.copy(startAtUs = moved.getValue(it.id)) }
}

/**
 * Posisi mulai terdekat dengan [desired] yang tidak menimpa [others], lalu
 * ditempelkan ke tepi klip (atau titik 0) kalau jaraknya dalam [snapUs].
 */
fun placeClip(others: List<UiClip>, desired: Long, duration: Long, snapUs: Long): Long {
    val slots = mutableListOf<LongRange>()
    var free = 0L
    for (clip in others.sortedBy { it.startAtUs }) {
        if (clip.startAtUs - free >= duration) slots += free..(clip.startAtUs - duration)
        free = maxOf(free, clip.startAtUs + clip.durationUs)
    }
    slots += free..Long.MAX_VALUE

    val (position, slot) = slots
        .map { desired.coerceIn(it.first, it.last) to it }
        .minBy { kotlin.math.abs(it.first - desired) }
    return when {
        position - slot.first <= snapUs -> slot.first
        slot.last - position <= snapUs -> slot.last
        else -> position
    }
}

/** Baris timeline dari atas ke bawah: visual terdepan dulu, audio di bawah. */
fun displayTracks(tracks: List<UiTrack>): List<UiTrack> =
    tracks.filter { it.kind != MediaKind.AUDIO }.reversed() + tracks.filter { it.kind == MediaKind.AUDIO }

private fun UiTrack.isFree(start: Long, duration: Long) =
    clips.none { start < it.startAtUs + it.durationUs && it.startAtUs < start + duration }

/**
 * Pindahkan klip [rows] baris ke bawah (negatif = ke atas) pada tampilan
 * [displayTracks]. Masuk ke baris tujuan kalau sejenis dan kosong di waktu itu,
 * selain itu dibuatkan baris baru di posisi tersebut. Urutan hasil = urutan
 * gambar engine (yang terakhir paling depan).
 */
fun moveToRow(tracks: List<UiTrack>, clipId: String, rows: Int, newTrackId: String): List<UiTrack> {
    val source = tracks.find { t -> t.clips.any { it.id == clipId } } ?: return tracks
    val clip = source.clips.first { it.id == clipId }
    val audio = source.kind == MediaKind.AUDIO
    // Audio dan visual punya kelompok baris sendiri, tidak bisa saling tukar.
    val group = displayTracks(tracks).filter { (it.kind == MediaKind.AUDIO) == audio }
    val from = group.indexOfFirst { it.id == source.id }
    val to = (from + rows).coerceIn(-1, group.size)
    if (to == from) return tracks

    val target = group.getOrNull(to)
    val rest = source.copy(clips = source.clips - clip)
    val newGroup = group.map { if (it.id == source.id) rest else it }.toMutableList()
    if (target != null && target.kind == source.kind && target.isFree(clip.startAtUs, clip.durationUs)) {
        newGroup[to] = target.copy(clips = target.clips + clip)
    } else {
        val track = UiTrack(newTrackId, source.kind, source.name, listOf(clip))
        val at = if (to > from) to + 1 else to
        newGroup.add(at.coerceIn(0, newGroup.size), track)
    }
    val kept = newGroup.filter { it.clips.isNotEmpty() }
    val visual = if (audio) tracks.filter { it.kind != MediaKind.AUDIO } else kept.reversed()
    val sound = if (audio) kept else tracks.filter { it.kind == MediaKind.AUDIO }
    return visual + sound
}

/** Jarak geser supaya salah satu [points] pas di tepi terdekat dalam [snapUs]; null kalau tidak ada. */
fun snapDelta(points: List<Long>, edges: List<Long>, snapUs: Long): Pair<Long, Long>? =
    edges.flatMap { edge -> points.map { (edge - it) to edge } }
        .filter { kotlin.math.abs(it.first) <= snapUs }
        .minByOrNull { kotlin.math.abs(it.first) }

/** Pindahkan satu baris [rows] posisi ke bawah (negatif = ke atas), tetap di kelompoknya. */
fun moveTrack(tracks: List<UiTrack>, trackId: String, rows: Int): List<UiTrack> {
    val track = tracks.find { it.id == trackId } ?: return tracks
    val audio = track.kind == MediaKind.AUDIO
    val group = displayTracks(tracks).filter { (it.kind == MediaKind.AUDIO) == audio }.toMutableList()
    val from = group.indexOfFirst { it.id == trackId }
    val to = (from + rows).coerceIn(0, group.lastIndex)
    if (to == from) return tracks
    group.add(to, group.removeAt(from))
    val others = tracks.filter { (it.kind == MediaKind.AUDIO) != audio }
    return if (audio) others + group else group.reversed() + others
}
