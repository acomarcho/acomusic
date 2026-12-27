package dev.acomusic.app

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
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.os.PowerManager
import java.net.URL
import kotlin.concurrent.thread

/**
 * Keeps the app alive while music plays, and puts it in the notification shade, on the lock screen
 * and on headset buttons. The sound itself comes from Rune's player, or from
 * `Speaker` at another pitch or speed.
 */
class Sound : Service() {
    private val main = Handler(Looper.getMainLooper())
    private val rest = Runnable { stopSelf() }
    private lateinit var session: MediaSession
    private lateinit var audio: AudioManager
    private lateinit var awake: PowerManager.WakeLock
    private var art = ""
    private var cover: Bitmap? = null

    /** Android gives one app at a time the right to make sound. A call takes it for a while, another player for good. */
    private val turn = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
        .setAudioAttributes(AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
        .setOnAudioFocusChangeListener({ change ->
            if (change == AudioManager.AUDIOFOCUS_GAIN) {
                ours = true
                if (back) press(PLAY, 0)
                back = false
            } else if (change != AudioManager.AUDIOFOCUS_LOSS_TRANSIENT_CAN_DUCK) {
                ours = false
                if (change == AudioManager.AUDIOFOCUS_LOSS_TRANSIENT) {
                    back = now?.on == true
                    press(PAUSE, 0)
                } else pause()
            }
        }, main)
        .build()
    private var ours = false
    /** Play on when the call is over. */
    private var back = false

    /** Headphones were pulled out. */
    private val unplugged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) = pause()
    }

    override fun onBind(intent: Intent) = null

    override fun onCreate() {
        running = this
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Now playing", NotificationManager.IMPORTANCE_LOW))
        // Songs change while the screen is off, and nothing else keeps the phone awake in between.
        awake = getSystemService(PowerManager::class.java).newWakeLock(PowerManager.PARTIAL_WAKE_LOCK, "acomusic:sound")
        awake.setReferenceCounted(false)
        audio = getSystemService(AudioManager::class.java)
        session = MediaSession(this, "acomusic")
        session.setCallback(object : MediaSession.Callback() {
            override fun onPlay() = press(PLAY, 0)
            override fun onPause() = pause()
            override fun onSkipToNext() = press(NEXT, 0)
            override fun onSkipToPrevious() = press(PREVIOUS, 0)
            override fun onSeekTo(ms: Long) = press(SEEK, ms)
            override fun onCustomAction(action: String, extras: Bundle?) = press(REPEAT, 0)
        })
        // Without a next song its place stays empty, or repeat would move there. These names are from androidx.media.
        session.setExtras(Bundle().apply { putBoolean("android.media.playback.ALWAYS_RESERVE_SPACE_FOR.ACTION_SKIP_TO_NEXT", true) })
        session.isActive = true
        registerReceiver(unplugged, IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, id: Int): Int {
        show()
        intent?.action?.let { if (it == "$PAUSE") pause() else press(it.toInt(), 0) }
        return START_NOT_STICKY
    }

    /** The app was swiped away. */
    override fun onTaskRemoved(intent: Intent?) = stopSelf()

    override fun onDestroy() {
        running = null
        main.removeCallbacksAndMessages(null)
        audio.abandonAudioFocusRequest(turn)
        unregisterReceiver(unplugged)
        awake.release()
        session.release()
    }

    /** Someone wants quiet, so the music doesn't come back after a call either. */
    private fun pause() {
        press(PAUSE, 0)
        if (!back) return
        back = false
        show()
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
            .putString(MediaMetadata.METADATA_KEY_ALBUM, now.album)
            .putLong(MediaMetadata.METADATA_KEY_DURATION, now.length)
            .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, cover)
            .build())
        session.setPlaybackState(PlaybackState.Builder()
            // Not "buffering" while it waits for bytes: Android then takes the pause button away.
            .setState(if (now.on) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED, now.at, now.speed)
            .setActions(PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or PlaybackState.ACTION_PLAY_PAUSE or
                PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_SEEK_TO or
                (if (now.next) PlaybackState.ACTION_SKIP_TO_NEXT else 0))
            // Android 13 and later have room for it beside the others.
            .addCustomAction(when (now.repeat) {
                1 -> repeat("Repeat all", R.drawable.repeat_all)
                2 -> repeat("Repeat one", R.drawable.repeat_one)
                else -> repeat("Repeat off", R.drawable.repeat)
            })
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
            .apply { if (now.next) addAction(button(android.R.drawable.ic_media_next, "Next", NEXT)) }
            .setStyle(Notification.MediaStyle().setMediaSession(session.sessionToken).setShowActionsInCompactView(*(if (now.next) intArrayOf(0, 1, 2) else intArrayOf(0, 1))))
            .build())
        main.removeCallbacks(rest)
        if (now.on) {
            awake.acquire()
            if (!ours) {
                ours = audio.requestAudioFocus(turn) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED
                if (ours) back = false else press(PAUSE, 0)
            }
        } else {
            awake.release()
            // A call can be long. But some apps never give the sound back.
            main.postDelayed(rest, if (back) 2 * 60 * 60_000L else 10 * 60_000L)
        }
    }

    private fun repeat(label: String, icon: Int) = PlaybackState.CustomAction.Builder("repeat", label, icon).build()

    private fun button(icon: Int, label: String, what: Int): Notification.Action {
        val intent = Intent(this, Sound::class.java).setAction("$what")
        val press = PendingIntent.getForegroundService(this, what, intent, PendingIntent.FLAG_IMMUTABLE)
        @Suppress("DEPRECATION")
        return Notification.Action.Builder(icon, label, press).build()
    }

    private fun load(url: String) {
        if (url.isEmpty()) return
        thread {
            val bitmap = try {
                // Without a limit, a try on a connection that just died never ends, and no other one follows.
                val from = URL(url).openConnection().apply { connectTimeout = 10_000; readTimeout = 10_000 }
                from.getInputStream().use(BitmapFactory::decodeStream)
            } catch (_: Exception) { null }
            main.post {
                if (url == art && running === this) {
                    cover = bitmap
                    // The next change in the player tries again. Showing it now would, without an end.
                    if (bitmap == null) art = "" else show()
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
        private const val REPEAT = 6

        var running: Sound? = null
        var now: Now? = null

        /** Waits until something about the playing song changes. Both live in `platform/android.rs`. */
        @JvmStatic external fun next(): String
        @JvmStatic external fun press(what: Int, ms: Long)
    }
}
