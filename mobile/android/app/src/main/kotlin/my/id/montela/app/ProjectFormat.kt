package my.id.montela.app

import android.app.ActivityManager
import android.content.Context

/** Pilihan sisi terpendek video. */
val RESOLUTIONS = listOf(144, 270, 360, 540, 720, 1080, 1440)

/** 1440p hanya untuk HP dengan RAM sekitar 6 GB ke atas dan 8 inti prosesor. */
fun Context.maxResolution(): Int {
    val memory = ActivityManager.MemoryInfo()
    getSystemService(ActivityManager::class.java).getMemoryInfo(memory)
    val strong = memory.totalMem >= 5_500_000_000L && Runtime.getRuntime().availableProcessors() >= 8
    return if (strong) 1440 else 1080
}

/** Ukuran genap (syarat H.264) untuk rasio [w]:[h] dengan sisi terpendek [short]. */
fun sizeFor(w: Int, h: Int, short: Int): Pair<Int, Int> {
    fun side(ratio: Int) = Math.round(short.toDouble() * ratio / minOf(w, h) / 2).toInt() * 2
    return side(w) to side(h)
}
