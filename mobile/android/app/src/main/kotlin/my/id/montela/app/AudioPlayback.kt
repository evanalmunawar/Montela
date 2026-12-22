package my.id.montela.app

import android.media.MediaPlayer
import android.util.Log

/**
 * Suara preview: satu [MediaPlayer] per clip audio/video yang sedang dilewati
 * playhead. Export tidak lewat sini (mixdown-nya di engine).
 */
class AudioPlayback {
    private val players = mutableMapOf<String, MediaPlayer?>()

    fun sync(tracks: List<UiTrack>, media: List<ImportedMedia>, positionUs: Long) {
        val active = tracks.flatMap { it.clips }
            .filter { positionUs >= it.startAtUs && positionUs < it.startAtUs + it.durationUs }
            .associateBy { it.id }
        players.keys.filter { it !in active }.forEach { players.remove(it)?.release() }
        for ((id, clip) in active) {
            if (id in players) continue
            val item = media.find { it.sourceId == clip.sourceId }
            val path = item?.localPath
            // null tetap disimpan supaya tidak dicoba ulang tiap frame.
            players[id] = if (path == null || item?.kind == MediaKind.IMAGE) null else start(path, clip, positionUs)
        }
    }

    private fun start(path: String, clip: UiClip, positionUs: Long): MediaPlayer? {
        val player = MediaPlayer()
        return try {
            player.setDataSource(path)
            player.prepare()
            val offsetMs = (clip.sourceInUs + positionUs - clip.startAtUs) / 1_000L
            player.seekTo(offsetMs, MediaPlayer.SEEK_CLOSEST)
            player.start()
            player
        } catch (e: Exception) {
            Log.w("Montela", "Gagal memutar audio $path", e)
            player.release()
            null
        }
    }

    fun stop() {
        players.values.forEach { it?.release() }
        players.clear()
    }
}
