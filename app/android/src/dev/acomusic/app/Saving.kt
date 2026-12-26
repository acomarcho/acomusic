package dev.acomusic.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.os.PowerManager

/** Keeps the app alive while songs are being saved for offline. The saving itself happens in `saver.rs`. */
class Saving : Service() {
    private lateinit var awake: PowerManager.WakeLock

    override fun onBind(intent: Intent) = null

    override fun onCreate() {
        running = this
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Saving songs", NotificationManager.IMPORTANCE_LOW))
        awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "acomusic:saving")
        awake.setReferenceCounted(false)
        show()
        // The last song can finish while Android is still starting this.
        if (left == 0) stopSelf()
    }

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int) = START_NOT_STICKY

    /** The app was swiped away. It picks up where it was when it opens again. */
    override fun onTaskRemoved(intent: Intent?) = stopSelf()

    /** Android 15 allows six hours a day. */
    override fun onTimeout(id: Int, type: Int) = stopSelf()

    override fun onDestroy() {
        running = null
        awake.release()
    }

    private fun show() {
        // A song that takes longer than this is waiting for a network, and the phone may sleep.
        awake.acquire(10 * 60_000)
        startForeground(2, Notification.Builder(this, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(if (left == 1) "Saving 1 song" else "Saving $left songs")
            .setContentIntent(PendingIntent.getActivity(this, 0,
                packageManager.getLaunchIntentForPackage(packageName), PendingIntent.FLAG_IMMUTABLE))
            .build())
    }

    companion object {
        private const val CHANNEL = "saving"
        private var running: Saving? = null
        private var left = 0

        fun hear(app: Context, now: Int) {
            left = now
            val service = running
            if (now == 0) service?.stopSelf()
            else if (service != null) service.show()
            // Not allowed once the app is out of sight. Saving then goes on for as long as the app lives.
            else try { app.startForegroundService(Intent(app, Saving::class.java)) } catch (_: IllegalStateException) {}
        }

        /** Waits until the number of songs still to save changes. Lives in `platform/android.rs`. */
        @JvmStatic external fun next(): Int
    }
}
