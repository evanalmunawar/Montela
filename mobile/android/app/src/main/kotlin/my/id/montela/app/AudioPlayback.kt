package my.id.montela.app

import android.media.MediaPlayer
import android.media.PlaybackParams
import android.util.Log
import kotlin.math.abs

/** Klip berikutnya disiapkan sejauh ini sebelum playhead sampai. */
private const val PRELOAD_US = 1_500_000L

/** Selisih yang masih dianggap sambungan menerus. */
private const val JOIN_TOLERANCE_US = 40_000L

/**
 * Suara preview: satu [MediaPlayer] per clip audio/video yang sedang dilewati
 * playhead. Sambungan hasil split memakai player yang sama; klip lain disiapkan
 * lebih dulu di belakang layar, supaya playback tidak tersendat di sambungan.
 * Export tidak lewat sini (mixdown-nya di engine).
 */
class AudioPlayback {
    private class Voice(var clip: UiClip) {
        /** null = klip tanpa suara (gambar/file hilang), disimpan agar tidak dicoba ulang. */
        var player: MediaPlayer? = null
        var ready = false
        var playing = false
    }

    private val voices = mutableMapOf<String, Voice>()

    fun sync(tracks: List<UiTrack>, media: List<ImportedMedia>, positionUs: Long) {
        val clips = tracks.flatMap { it.clips }
        val active = clips.filter { positionUs >= it.startAtUs && positionUs < it.startAtUs + it.durationUs }
        val upcoming = clips.filter { it.startAtUs > positionUs && it.startAtUs <= positionUs + PRELOAD_US }

        // Sambungan menerus: pindahkan player yang sedang jalan ke klip lanjutannya.
        for (clip in active) {
            if (voices[clip.id]?.playing == true) continue
            val previous = voices.entries.firstOrNull { (id, voice) ->
                voice.playing && active.none { it.id == id } && continues(voice.clip, clip)
            } ?: continue
            voices.remove(previous.key)
            voices.remove(clip.id)?.player?.release()
            voices[clip.id] = previous.value.also { it.clip = clip }
        }

        val wanted = (active + upcoming).map { it.id }.toSet()
        voices.keys.filter { it !in wanted }.forEach { voices.remove(it)?.player?.release() }

        for (clip in active) {
            val voice = voices.getOrPut(clip.id) { prepare(clip, media, positionUs - clip.startAtUs) }
            val gain = clip.gainAt(positionUs - clip.startAtUs)
            voice.player?.setVolume(gain, gain)
            if (!voice.playing) {
                voice.playing = true
                if (voice.ready) voice.player?.let { start(it, voice.clip) }
            }
        }
        for (clip in upcoming) {
            if (clip.id in voices || active.any { continues(it, clip) }) continue
            voices[clip.id] = prepare(clip, media, 0L)
        }
    }

    private fun continues(before: UiClip, after: UiClip) =
        before.sourceId == after.sourceId &&
            abs(before.startAtUs + before.durationUs - after.startAtUs) <= JOIN_TOLERANCE_US &&
            before.speed == after.speed &&
            abs(before.sourceInUs + before.toSourceUs(before.durationUs) - after.sourceInUs) <= JOIN_TOLERANCE_US

    /** Buka file dan seek tanpa menahan UI; mulai sendiri kalau sudah waktunya. */
    private fun prepare(clip: UiClip, media: List<ImportedMedia>, offsetUs: Long): Voice {
        val voice = Voice(clip)
        val item = media.find { it.sourceId == clip.sourceId }
        val path = item?.localPath
        if (path == null || item.kind == MediaKind.IMAGE) return voice
        val player = MediaPlayer()
        try {
            player.setDataSource(path)
            player.setOnPreparedListener {
                it.seekTo((clip.sourceInUs + clip.toSourceUs(offsetUs)) / 1_000L, MediaPlayer.SEEK_CLOSEST)
            }
            player.setOnSeekCompleteListener {
                voice.ready = true
                if (voice.playing) start(it, voice.clip)
            }
            player.setOnErrorListener { _, what, extra ->
                Log.w("Montela", "Gagal memutar audio $path ($what, $extra)")
                true
            }
            voice.player = player
            player.prepareAsync()
        } catch (e: Exception) {
            Log.w("Montela", "Gagal memutar audio $path", e)
            player.release()
            voice.player = null
        }
        return voice
    }

    private fun start(player: MediaPlayer, clip: UiClip) {
        // Mengisi playbackParams bisa langsung memulai player, jadi hanya saat mau main.
        if (clip.speed != 1f) {
            try {
                player.playbackParams = PlaybackParams().setSpeed(clip.speed).setPitch(1f)
            } catch (e: Exception) {
                Log.w("Montela", "Kecepatan ${clip.speed}x tidak didukung perangkat", e)
            }
        }
        player.start()
    }

    fun stop() {
        voices.values.forEach { it.player?.release() }
        voices.clear()
    }
}
