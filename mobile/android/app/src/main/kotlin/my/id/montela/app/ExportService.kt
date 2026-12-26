package my.id.montela.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.Environment
import android.os.IBinder
import android.os.PowerManager
import android.os.SystemClock
import android.util.Log
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import uniffi.montela_mobile.ExportProgressListener
import uniffi.montela_mobile.MontelaEngine

private const val CHANNEL = "export"
private const val PROGRESS_ID = 1
private const val DONE_ID = 2
private const val ACTION_CANCEL = "my.id.montela.app.CANCEL_EXPORT"

private fun notification(context: Context, title: String, percent: Int? = null, eta: String? = null): Notification {
    val manager = context.getSystemService(NotificationManager::class.java)
    manager.createNotificationChannel(NotificationChannel(CHANNEL, "Ekspor video", NotificationManager.IMPORTANCE_LOW))
    val open = context.packageManager.getLaunchIntentForPackage(context.packageName)
    val builder = NotificationCompat.Builder(context, CHANNEL)
        .setSmallIcon(android.R.drawable.stat_sys_upload)
        .setContentTitle(title)
        .setContentIntent(PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE))
        .setOnlyAlertOnce(true)
    if (percent != null) {
        val cancel = PendingIntent.getService(
            context, 0, Intent(context, ExportService::class.java).setAction(ACTION_CANCEL), PendingIntent.FLAG_IMMUTABLE,
        )
        builder.setProgress(100, percent, false).setContentText(listOfNotNull("$percent%", eta).joinToString(" • "))
            .setOngoing(true)
            // Tanpa ini Android 12+ menunda notifikasi 10 detik.
            .setForegroundServiceBehavior(NotificationCompat.FOREGROUND_SERVICE_IMMEDIATE)
            .addAction(0, "Batalkan", cancel)
    } else {
        builder.setAutoCancel(true)
    }
    return builder.build()
}

/**
 * Ekspor yang sedang atau terakhir berjalan. Hidup selama proses aplikasi,
 * jadi tidak ikut berhenti kalau layarnya ditutup. Diakses dari thread utama.
 */
object ExportJob {
    /** 0..1 selama berjalan, null kalau tidak ada ekspor. */
    var progress by mutableStateOf<Float?>(null)
        private set
    var result by mutableStateOf<SavedVideo?>(null)
        private set

    /** Nama dan id project yang sedang atau terakhir diekspor. */
    var name by mutableStateOf("")
        private set
    var projectId: String? = null
        private set
    /** Perkiraan sisa waktu; null = belum bisa dihitung. */
    var remainingSeconds by mutableStateOf<Long?>(null)
        private set
    var cancelling by mutableStateOf(false)
        private set
    private var engine: MontelaEngine? = null

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    fun remainingText(): String? {
        if (cancelling) return "Membatalkan…"
        val seconds = remainingSeconds ?: return null
        return when {
            seconds >= 90 -> "sisa ± ${(seconds + 30) / 60} menit"
            seconds > 5 -> "sisa ± $seconds detik"
            else -> "hampir selesai"
        }
    }

    fun cancel() {
        if (progress == null) return
        cancelling = true
        engine?.cancelExport()
    }

    fun clearResult() {
        result = null
    }

    fun start(
        context: Context,
        /** Engine khusus ekspor, terpisah dari engine preview supaya editor tetap jalan. */
        engine: MontelaEngine,
        prepare: (MontelaEngine) -> Unit,
        projectName: String,
        id: String?,
        spec: ExportSpec,
        onDone: (error: String?) -> Unit,
    ) {
        if (progress != null) return
        val app = context.applicationContext
        progress = 0f
        result = null
        name = projectName
        projectId = id
        remainingSeconds = null
        cancelling = false
        this.engine = engine
        var startedAt = 0L
        var startedFrom = 0f
        ContextCompat.startForegroundService(app, Intent(app, ExportService::class.java))
        scope.launch {
            var error: String? = null
            try {
                var percent = 0
                val listener = object : ExportProgressListener {
                    override fun onProgress(frame: ULong, totalFrames: ULong) {
                        if (totalFrames == 0UL) return
                        val done = frame.toFloat() / totalFrames.toFloat()
                        scope.launch {
                            if (progress == null) return@launch
                            progress = done
                            // Kecepatan diukur sejak frame pertama, tanpa waktu persiapan.
                            val now = SystemClock.elapsedRealtime()
                            if (startedAt == 0L) {
                                startedAt = now
                                startedFrom = done
                            } else if (now - startedAt > 2000 && done > startedFrom) {
                                remainingSeconds = ((now - startedAt) * (1 - done) / (done - startedFrom) / 1000).toLong()
                            }
                            // Notifikasi cukup diperbarui tiap persen.
                            if ((done * 100).toInt() != percent) {
                                percent = (done * 100).toInt()
                                app.getSystemService(NotificationManager::class.java)
                                    .notify(PROGRESS_ID, notification(app, "Mengekspor $name", percent, remainingText()))
                            }
                        }
                    }
                }
                result = withContext(Dispatchers.IO) {
                    prepare(engine)
                    val safe = projectName.replace(Regex("[^\\p{L}\\p{N} _-]"), "").trim().ifBlank { "project" }
                    val base = "montela-$safe-${System.currentTimeMillis() / 1000}"
                    when (spec) {
                        is ExportSpec.Video -> {
                            val file = java.io.File(app.cacheDir, "$base.mp4")
                            try {
                                engine.export(
                                    file.absolutePath, spec.width.toUInt(), spec.height.toUInt(), spec.fps.toUInt(), listener,
                                )
                                saveVideoToGallery(app, file)
                            } finally {
                                // Sisa file (termasuk yang dibatalkan) dibuang.
                                file.delete()
                            }
                        }
                        is ExportSpec.Audio -> {
                            val file = java.io.File(app.cacheDir, "$base.mp3")
                            val target = PublicFile(app, file.name, "audio/mpeg", Environment.DIRECTORY_MUSIC)
                            try {
                                engine.exportAudio(file.absolutePath, spec.kbps.toUInt(), listener)
                                target.open().use { out -> file.inputStream().use { it.copyTo(out) } }
                                target.publish()
                            } catch (e: Exception) {
                                target.discard()
                                throw e
                            } finally {
                                file.delete()
                            }
                        }
                        is ExportSpec.Frames -> {
                            val target = PublicFile(app, "$base.zip", "application/zip", Environment.DIRECTORY_DOCUMENTS)
                            try {
                                val finished = writeFrameZip(engine, spec, target.open(), { cancelling }) { done, total ->
                                    listener.onProgress(done.toULong(), total.toULong())
                                }
                                if (finished) target.publish() else null.also { target.discard() }
                            } catch (e: Throwable) {
                                target.discard()
                                throw e
                            }
                        }
                    }
                }
            } catch (e: Exception) {
                if (!cancelling) {
                    Log.e("Montela", "Export gagal", e)
                    error = e.message ?: e.javaClass.simpleName
                }
            } finally {
                progress = null
                this@ExportJob.engine = null
                engine.close()
                ExportService.stop()
                app.getSystemService(NotificationManager::class.java).notify(
                    DONE_ID,
                    notification(
                        app,
                        when {
                            error != null -> "Ekspor gagal"
                            result != null -> "Ekspor selesai: ${result?.location}"
                            else -> "Ekspor dibatalkan"
                        },
                    ),
                )
                onDone(error)
            }
        }
    }
}

/** Menjaga proses tetap jalan (juga saat layar mati) selama ekspor. */
class ExportService : Service() {
    private var wakeLock: PowerManager.WakeLock? = null

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_CANCEL) {
            ExportJob.cancel()
            return START_NOT_STICKY
        }
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        ServiceCompat.startForeground(this, PROGRESS_ID, notification(this, "Mengekspor ${ExportJob.name}", 0), type)
        // Ekspor bisa saja sudah selesai sebelum service sempat mulai.
        if (ExportJob.progress == null) {
            stopSelf()
        } else {
            running = this
            wakeLock = getSystemService(PowerManager::class.java)
                .newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "montela:export")
                .apply { acquire(3 * 60 * 60 * 1000L) }
        }
        return START_NOT_STICKY
    }

    // Android 15 membatasi lama service jenis ini.
    override fun onTimeout(startId: Int, fgsType: Int) = stopSelf()

    override fun onDestroy() {
        running = null
        wakeLock?.takeIf { it.isHeld }?.release()
    }

    companion object {
        private var running: ExportService? = null

        fun stop() {
            running?.let {
                ServiceCompat.stopForeground(it, ServiceCompat.STOP_FOREGROUND_REMOVE)
                it.stopSelf()
            }
        }
    }
}
