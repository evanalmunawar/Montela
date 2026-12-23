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
