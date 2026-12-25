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
import android.os.IBinder
import android.os.PowerManager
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

private fun notification(context: Context, title: String, percent: Int? = null): Notification {
    val manager = context.getSystemService(NotificationManager::class.java)
    manager.createNotificationChannel(NotificationChannel(CHANNEL, "Ekspor video", NotificationManager.IMPORTANCE_LOW))
    val open = context.packageManager.getLaunchIntentForPackage(context.packageName)
    val builder = NotificationCompat.Builder(context, CHANNEL)
        .setSmallIcon(android.R.drawable.stat_sys_upload)
        .setContentTitle(title)
        .setContentIntent(PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE))
        .setOnlyAlertOnce(true)
    if (percent != null) builder.setProgress(100, percent, false).setContentText("$percent%").setOngoing(true)
    else builder.setAutoCancel(true)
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

    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    fun clearResult() {
        result = null
    }

    fun start(
        context: Context,
        engine: MontelaEngine,
        projectJson: String,
        width: Int,
        height: Int,
        fps: Int,
        onDone: (error: String?) -> Unit,
    ) {
        if (progress != null) return
        val app = context.applicationContext
        progress = 0f
        result = null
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
                            // Notifikasi cukup diperbarui tiap persen.
                            if ((done * 100).toInt() != percent) {
                                percent = (done * 100).toInt()
                                app.getSystemService(NotificationManager::class.java)
                                    .notify(PROGRESS_ID, notification(app, "Mengekspor video", percent))
                            }
                        }
                    }
                }
                result = withContext(Dispatchers.IO) {
                    val file = java.io.File(app.cacheDir, "montela-export-${System.currentTimeMillis()}.mp4")
                    engine.loadProjectJson(projectJson)
                    engine.export(file.absolutePath, width.toUInt(), height.toUInt(), fps.toUInt(), listener)
                    saveVideoToGallery(app, file)
                }
            } catch (e: Exception) {
                Log.e("Montela", "Export gagal", e)
                error = e.message ?: e.javaClass.simpleName
            } finally {
                progress = null
                ExportService.stop()
                app.getSystemService(NotificationManager::class.java).notify(
                    DONE_ID,
                    notification(app, if (error == null) "Ekspor selesai, tersimpan di galeri" else "Ekspor gagal"),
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
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        ServiceCompat.startForeground(this, PROGRESS_ID, notification(this, "Mengekspor video", 0), type)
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
