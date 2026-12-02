package dev.oneforall.app

import android.Manifest
import android.app.*
import android.app.job.JobParameters
import android.app.job.JobService
import android.content.*
import android.content.pm.PackageManager
import android.content.pm.ServiceInfo
import android.net.Uri
import android.os.*
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat

/** Keeps the app alive while it downloads, also when it is closed. */
class Downloads : Service(), Queue.Host {
    override fun onBind(intent: Intent?) = null

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        Queue.open(this)
        channels(this)
        val type = if (Build.VERSION.SDK_INT >= 29) ServiceInfo.FOREGROUND_SERVICE_TYPE_DATA_SYNC else 0
        try {
            ServiceCompat.startForeground(this, 1, running(this, "Getting ready", 0f, null), type)
        } catch (e: IllegalStateException) {
            // Android allows this only for some hours a day.
            refusedUntil = SystemClock.elapsedRealtime() + HOUR
            Queue.schedule()
            stopSelf()
            return START_NOT_STICKY
        }
        intent?.getStringExtra("cancel")?.let(Queue::cancel)
        Queue.attach(this)
        return START_STICKY
    }

    override fun idle() {
        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    override fun onTimeout(startId: Int, fgsType: Int) {
        refusedUntil = SystemClock.elapsedRealtime() + HOUR
        Queue.detach(this)
        idle()
    }

    override fun onDestroy() { Queue.detach(this); super.onDestroy() }

    companion object {
        private const val RUNNING = "running"
        private const val DONE = "done"
        private var refusedUntil = 0L

        /** False when Android does not let it start now, as from the background. */
        fun start(c: Context): Boolean {
            if (SystemClock.elapsedRealtime() < refusedUntil) return false
            return try { ContextCompat.startForegroundService(c, Intent(c, Downloads::class.java)); true } catch (e: IllegalStateException) { false } catch (e: SecurityException) { false }
        }

        fun channels(c: Context) {
            if (Build.VERSION.SDK_INT < 26) return
            val m = c.getSystemService(NotificationManager::class.java)
            m.createNotificationChannel(NotificationChannel(RUNNING, "Downloading", NotificationManager.IMPORTANCE_LOW))
            m.createNotificationChannel(NotificationChannel(DONE, "Finished", NotificationManager.IMPORTANCE_DEFAULT))
        }

        private fun running(c: Context, title: String, percent: Float, id: String?): Notification {
            val open = PendingIntent.getActivity(c, 0, Intent(c, MainActivity::class.java), PendingIntent.FLAG_IMMUTABLE)
            return NotificationCompat.Builder(c, RUNNING).setSmallIcon(R.drawable.ic_down).setContentTitle(title).setOngoing(true).setOnlyAlertOnce(true)
                .setProgress(100, percent.toInt().coerceIn(0, 100), percent <= 0).setContentIntent(open)
                .apply {
                    if (id != null) {
                        val stop = Intent(c, Downloads::class.java).putExtra("cancel", id)
                        addAction(0, "Stop", PendingIntent.getService(c, id.hashCode(), stop, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT))
                    }
                }.build()
        }

        fun progress(c: Context, title: String, percent: Float, id: String) =
            c.getSystemService(NotificationManager::class.java).notify(1, running(c, title, percent, id))

        fun notify(c: Context, id: Int, title: String, text: String, intent: Intent) {
            if (Build.VERSION.SDK_INT >= 33 && ContextCompat.checkSelfPermission(c, Manifest.permission.POST_NOTIFICATIONS) != PackageManager.PERMISSION_GRANTED) return
            val open = PendingIntent.getActivity(c, id, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
            val n = NotificationCompat.Builder(c, DONE).setSmallIcon(R.drawable.ic_down).setContentTitle(title).setContentText(text).setAutoCancel(true).setContentIntent(open).build()
            c.getSystemService(NotificationManager::class.java).notify(id, n)
        }

        /** Opens it in a player. This app takes files too, to convert them, which is not what
         * Open means, so it is never the one to open. Null when nothing else can. */
        fun openIntent(c: Context, uri: Uri, mime: String): Intent? {
            val i = Intent(Intent.ACTION_VIEW).setDataAndType(uri, mime).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION or Intent.FLAG_ACTIVITY_NEW_TASK)
            val all = c.packageManager.queryIntentActivities(i, PackageManager.MATCH_DEFAULT_ONLY).map { it.activityInfo.packageName }.distinct()
            val others = all - c.packageName
            val usual = c.packageManager.resolveActivity(i, PackageManager.MATCH_DEFAULT_ONLY)?.activityInfo?.packageName
            return when {
                c.packageName !in all || usual in others -> i
                others.isEmpty() -> null
                others.size == 1 -> i.setPackage(others[0])
                else -> Intent.createChooser(i, null).putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, arrayOf(ComponentName(c, ConvertActivity::class.java))).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
            }
        }
    }
}

/** Rings for what was planned, and sets the clock again after the phone was switched off. */
class Alarm : BroadcastReceiver() {
    override fun onReceive(c: Context, intent: Intent) {
        Queue.open(c)
        // Right after switching on, Android lets nothing but a job begin.
        if (intent.action == null) Queue.start() else Queue.begin()
    }
}

/** Where Android lets the app work in the background: the same queue, without the service. */
class Later : JobService(), Queue.Host {
    private var running: JobParameters? = null

    override fun onStartJob(p: JobParameters): Boolean {
        Queue.open(this)
        Downloads.channels(this)
        if (Queue.working || Downloads.start(this)) return false
        running = p
        Handler(Looper.getMainLooper()).post { if (running != null) Queue.attach(this) }
        return true
    }

    override fun idle() {
        running?.let { jobFinished(it, false) }
        running = null
        getSystemService(NotificationManager::class.java).cancel(1)
    }

    override fun onStopJob(p: JobParameters): Boolean {
        running = null
        Queue.detach(this)
        getSystemService(NotificationManager::class.java).cancel(1)
        return true
    }
}
