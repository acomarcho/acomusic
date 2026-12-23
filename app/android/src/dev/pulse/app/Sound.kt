package dev.pulse.app

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.media.AudioAttributes
import android.media.AudioManager
import android.media.AudioPlaybackConfiguration
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import java.net.URL
import kotlin.concurrent.thread

/**
 * Keeps the app alive while music plays, and puts it in the notification shade, on the lock screen
 * and on headset buttons. The sound itself comes from Rune's player.
 */
class Sound : Service() {
    private val main = Handler(Looper.getMainLooper())
    private val rest = Runnable { stopSelf() }
    private lateinit var session: MediaSession
    private lateinit var awake: PowerManager.WakeLock
    private var art = ""
    private var cover: Bitmap? = null

    /**
     * A phone call or another music app took the sound. Rune then goes quiet but still says it is
     * playing. Android tells which players are making sound, and Rune's are the "movie" ones.
     */
    private val others = object : AudioManager.AudioPlaybackCallback() {
        override fun onPlaybackConfigChanged(configs: List<AudioPlaybackConfiguration>) {
            main.removeCallbacks(quiet)
            if (configs.none { it.audioAttributes.contentType == AudioAttributes.CONTENT_TYPE_MOVIE }) main.postDelayed(quiet, 500)
        }
    }
    private val quiet = Runnable { if (now?.loading == false) press(PAUSE, 0) }

    /** Headphones were pulled out. */
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = press(PAUSE, 0)
    }

    override fun onBind(intent: Intent) = null

    override fun onCreate() {
        running = this
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Now playing", NotificationManager.IMPORTANCE_LOW))
        // Songs change while the screen is off, and nothing else keeps the phone awake in between.
        awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "pulse:sound")
        awake.setReferenceCounted(false)
        session = MediaSession(this, "pulse")
        session.setCallback(object : MediaSession.Callback() {
            override fun onPlay() = press(PLAY, 0)
            override fun onPause() = press(PAUSE, 0)
            override fun onSkipToNext() = press(NEXT, 0)
            override fun onSkipToPrevious() = press(PREVIOUS, 0)
            override fun onSeekTo(ms: Long) = press(SEEK, ms)
        })
        session.isActive = true
        getSystemService(AudioManager::class.java).registerAudioPlaybackCallback(others, main)
        registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        show()
        intent?.action?.let { press(it.toInt(), 0) }
        return START_NOT_STICKY
    }

    /** The app was swiped away. */
    override fun onTaskRemoved(intent: Intent?) = stopSelf()

    override fun onDestroy() {
        running = null
        main.removeCallbacksAndMessages(null)
        getSystemService(AudioManager::class.java).unregisterAudioPlaybackCallback(others)
        unregisterReceiver(unplugged)
        awake.release()
        session.release()
    }

    fun show() {
        val now = now ?: return
        if (now.art != art) {
            art = now.art
            cover = null
            load(art)
        }
        session.setMetadata(MediaMetadata.Builder()
            .putString(MediaMetadata.METADATA_KEY_TITLE, now.title)
            .putString(MediaMetadata.METADATA_KEY_ARTIST, now.artist)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, now.length)
            .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover)
            .build())
        session.setPlaybackState(PlaybackState.Builder()
            .setState(if (now.on) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED, now.at, 1f)
            .setActions(PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
                PlaybackState.ACTION_SKIP_TO_NEXT or PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_SEEK_TO)
            .build())
        startForeground(1, Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.play)
            .setContentTitle(now.title)
            .setContentText(now.artist)
            .setLargeIcon(cover)
            .setContentIntent(PendingIntent.getActivity(this, 0,
                packageManager.getLaunchIntentForPackage(packageName), PendingIntent.FLAG_IMMUTABLE))
            // Android 13 and later draw the buttons from the session instead.
            .addAction(button(android.R.drawable.ic_media_previous, "Previous", PREVIOUS))
            .addAction(if (now.on) button(android.R.drawable.ic_media_pause, "Pause", PAUSE)
                else button(android.R.drawable.ic_media_play, "Play", PLAY))
            .addAction(button(android.R.drawable.ic_media_next, "Next", NEXT))
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(0, 1, 2))
            .build())
        main.removeCallbacks(rest)
        if (now.on) awake.acquire() else {
            awake.release()
            main.postDelayed(rest, 10 * 60_000)
        }
    }

    private fun button(icon: Int, label: String, what: Int): Notification.Action {
        val intent = Intent(this, Sound::class.java).setAction("$what")
        val press = PendingIntent.getForegroundService(this, what, intent, PendingIntent.FLAG_IMMUTABLE)
        @Suppress("DEPRECATION")
        return Notification.Action.Builder(icon, label, press).build()
    }

    private fun load(url: String) {
        if (url.isEmpty()) return
        thread {
            val bitmap = try { URL(url).openStream().use(BitmapFactory::decodeStream) } catch (_: Exception) { null }
            main.post {
                if (url == art && running === this) {
                    cover = bitmap
                    show()
                }
            }
        }
    }

    companion object {
        private const val CHANNEL = "sound"
        const val CHECK = 0
        private const val PLAY = 1
        private const val PAUSE = 2
        private const val NEXT = 3
        private const val PREVIOUS = 4
        private const val SEEK = 5

        var running: Sound? = null
        var now: Now? = null

        /** Waits until something about the playing song changes. Both live in `phone.rs`. */
        @JvmStatic external fun next(): String
        @JvmStatic external fun press(what: Int, ms: Long)
    }
}
