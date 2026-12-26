package my.id.montela.app

/** Apa yang diekspor. */
sealed class ExportSpec {
    data class Video(val width: Int, val height: Int, val fps: Int) : ExportSpec()

    /** Gambar per frame dalam ZIP; [width] x [height] = ukuran project x [scale]. */
    data class Frames(
        val fps: Int,
        val scale: Double,
        val width: Int,
        val height: Int,
        val startUs: Long,
        val endUs: Long,
        val png: Boolean,
    ) : ExportSpec() {
        val count: Int get() = ((endUs - startUs) * fps + 999_999L).div(1_000_000L).toInt().coerceAtLeast(1)
    }

    data class Audio(val kbps: Int) : ExportSpec()
}
