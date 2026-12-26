package my.id.montela.app

import android.Manifest
import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.pm.PackageInstaller
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.os.Build
import android.provider.Settings
import android.widget.Toast
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import org.json.JSONObject
import java.io.File
import java.net.HttpURLConnection
import java.net.URL

private const val RELEASE = "https://github.com/evanalmunawar/Montela/releases/download/develop"

private var updateRequest by mutableIntStateOf(0)

/** Cek update manual dari sidebar. */
fun requestUpdateCheck() {
    updateRequest++
}

private class Update(val build: Int, val changes: List<String>)

private fun open(url: String) = (URL(url).openConnection() as HttpURLConnection).apply {
    connectTimeout = 10_000
    readTimeout = 30_000
    useCaches = false
}

/** Versi yang lebih baru dari yang terpasang, atau null (termasuk saat offline). */
private suspend fun checkUpdate(): Update? = withContext(Dispatchers.IO) {
    runCatching {
        val json = JSONObject(open("$RELEASE/update.json").inputStream.bufferedReader().use { it.readText() })
        val build = json.getInt("build")
        if (build <= BuildConfig.VERSION_CODE) return@runCatching null
        val changes = json.getJSONArray("changes")
        // Hanya perubahan sejak commit yang terpasang.
        val titles = (0 until changes.length()).map { changes.getJSONObject(it) }
            .takeWhile { it.getString("sha") != BuildConfig.GIT_SHA }
            .map { it.getString("title") }
        Update(build, titles)
    }.getOrNull()
}

private suspend fun download(context: Context, build: Int, onProgress: (Float) -> Unit): File = withContext(Dispatchers.IO) {
    val folder = File(context.cacheDir, "update").apply { mkdirs() }
    val target = File(folder, "montela-$build.apk")
    if (target.exists()) return@withContext target
    folder.listFiles()?.forEach { it.delete() }
    val part = File(folder, "montela.part")
    val connection = open("$RELEASE/app-${Build.SUPPORTED_ABIS.first()}-release.apk")
    check(connection.responseCode == HttpURLConnection.HTTP_OK)
    val total = connection.contentLengthLong
    connection.inputStream.use { input ->
        part.outputStream().use { output ->
            val buffer = ByteArray(64 * 1024)
            var done = 0L
            while (true) {
                val read = input.read(buffer)
                if (read < 0) break
                output.write(buffer, 0, read)
                done += read
                if (total > 0) onProgress(done.toFloat() / total)
            }
            check(total <= 0 || done == total)
        }
    }
    check(part.renameTo(target))
    target
}

private const val INSTALL_STATUS = "my.id.montela.app.INSTALL_STATUS"
private const val CHANNEL = "update"

/** Hasil pemasangan dari [UpdateReceiver] yang perlu dilihat pop-up. */
private var installMessage by mutableStateOf<String?>(null)

private fun allowed(context: Context): Boolean {
    if (context.packageManager.canRequestPackageInstalls()) return true
    context.startActivity(
        Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
            .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
    )
    return false
}

/** Pasang lewat sesi PackageInstaller; di Android 12+ memperbarui diri sendiri bisa tanpa konfirmasi. */
private suspend fun install(context: Context, apk: File) = withContext(Dispatchers.IO) {
    val installer = context.packageManager.packageInstaller
    // Sesi lama yang tertinggal dibuang.
    installer.mySessions.forEach { runCatching { installer.abandonSession(it.sessionId) } }
    val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL).apply {
        setAppPackageName(context.packageName)
        setSize(apk.length())
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        }
    }
    val id = installer.createSession(params)
    installer.openSession(id).use { session ->
        apk.inputStream().use { input ->
            session.openWrite("base.apk", 0, apk.length()).use { output ->
                input.copyTo(output)
                session.fsync(output)
            }
        }
        // Harus mutable: sistem menambahkan status ke dalam intent.
        val mutable = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) PendingIntent.FLAG_MUTABLE else 0
        val status = Intent(context, UpdateReceiver::class.java).setAction(INSTALL_STATUS)
        session.commit(
            PendingIntent.getBroadcast(context, id, status, PendingIntent.FLAG_UPDATE_CURRENT or mutable).intentSender,
        )
    }
}

class UpdateReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_MY_PACKAGE_REPLACED) {
            notifyUpdated(context)
            return
        }
        if (intent.action != INSTALL_STATUS) return
        when (intent.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                // HP ini tetap minta konfirmasi.
                @Suppress("DEPRECATION")
                val confirm = intent.getParcelableExtra<Intent>(Intent.EXTRA_INTENT) ?: return
                context.startActivity(confirm.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                installMessage = "Konfirmasi pemasangan di layar Android."
            }
            PackageInstaller.STATUS_SUCCESS -> Unit
            else -> installMessage = "Gagal memasang. Coba lagi."
        }
    }

    /** Aplikasi tertutup sesudah dipasang; notifikasi ini untuk membukanya lagi. */
    private fun notifyUpdated(context: Context) {
        if (!BuildConfig.UPDATE_ENABLED) return
        val manager = context.getSystemService(NotificationManager::class.java)
        if (!manager.areNotificationsEnabled()) return
        manager.createNotificationChannel(NotificationChannel(CHANNEL, "Update", NotificationManager.IMPORTANCE_DEFAULT))
        val open = context.packageManager.getLaunchIntentForPackage(context.packageName) ?: return
        manager.notify(
            42,
            Notification.Builder(context, CHANNEL)
                .setSmallIcon(android.R.drawable.stat_sys_download_done)
                .setContentTitle("Montela sudah diperbarui (build ${BuildConfig.VERSION_CODE})")
                .setContentText("Ketuk untuk membuka")
                .setContentIntent(PendingIntent.getActivity(context, 0, open, PendingIntent.FLAG_IMMUTABLE))
                .setAutoCancel(true)
                .build(),
        )
    }
}

/** Pop-up "ada versi baru" saat aplikasi dibuka. */
@Composable
fun UpdatePrompt() {
    val context = LocalContext.current.applicationContext
    val scope = rememberCoroutineScope()
    var update by remember { mutableStateOf<Update?>(null) }
    var dismissed by rememberSaveable { mutableStateOf(false) }
    var progress by remember { mutableFloatStateOf(0f) }
    var busy by remember { mutableStateOf(false) }
    var message by remember { mutableStateOf<String?>(null) }

    LaunchedEffect(Unit) { if (!dismissed) update = checkUpdate() }
    LaunchedEffect(installMessage) {
        installMessage?.let {
            message = it
            busy = false
            installMessage = null
        }
    }
    // Izin notifikasi untuk pemberitahuan "sudah diperbarui"; ditolak pun update tetap jalan.
    val askNotification = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) {}

    LaunchedEffect(updateRequest) {
        if (updateRequest == 0) return@LaunchedEffect
        val latest = checkUpdate()
        if (latest == null) {
            Toast.makeText(context, "Tidak ada update (atau sedang offline)", Toast.LENGTH_SHORT).show()
        } else {
            update = latest
            dismissed = false
        }
        updateRequest = 0
    }

    val found = update ?: return
    if (dismissed) return
    AlertDialog(
        onDismissRequest = { if (!busy) dismissed = true },
        title = { Text("Versi baru (build ${found.build})") },
        text = {
            Column {
                Column(modifier = Modifier.heightIn(max = 260.dp).verticalScroll(rememberScrollState())) {
                    found.changes.forEach { Text("• $it", modifier = Modifier.padding(bottom = 4.dp)) }
                }
                if (busy) LinearProgressIndicator(progress = { progress }, modifier = Modifier.fillMaxWidth().padding(top = 12.dp))
                message?.let { Text(it, modifier = Modifier.padding(top = 8.dp)) }
            }
        },
        confirmButton = {
            TextButton(
                enabled = !busy,
                onClick = {
                    message = null
                    if (!allowed(context)) {
                        message = "Izinkan Montela memasang aplikasi, lalu tekan Update lagi."
                        return@TextButton
                    }
                    if (Build.VERSION.SDK_INT >= 33) askNotification.launch(Manifest.permission.POST_NOTIFICATIONS)
                    busy = true
                    scope.launch {
                        runCatching {
                            val apk = download(context, found.build) { progress = it }
                            message = "Memasang… Aplikasi akan tertutup sendiri."
                            install(context, apk)
                        }.onFailure {
                            message = "Gagal mengunduh atau memasang. Coba lagi."
                            busy = false
                        }
                    }
                },
            ) { Text(if (busy) "Proses…" else "Update") }
        },
        dismissButton = { TextButton(enabled = !busy, onClick = { dismissed = true }) { Text("Nanti") } },
    )
}
