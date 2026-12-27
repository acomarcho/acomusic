package dev.acomusic.app

import android.app.Application
import android.content.Intent
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import dev.rune.RuneActivity
import kotlin.concurrent.thread

/** What is playing, as `platform/android.rs` writes it. */
class Now(line: String) {
    private val parts = line.split("\n")
    val on = parts[0] == "true"
    /** How fast the position moves on. 0 while the sound isn't here yet. */
    val speed = parts[1].toFloat()
    val at = parts[2].toLong()
    val length = parts[3].toLong()
    /** There is a song to skip to. */
    val next = parts[4] == "true"
    /** 0 is off, 1 is all, 2 is this song. */
    val repeat = parts[5].toInt()
    val art = parts[6]
    val title = parts[7]
    val artist = parts[8]
    val album = parts[9]
}

class Screen : RuneActivity() {
    override fun onCreate(state: Bundle?) {
        super.onCreate(state)
        now = this
    }

    override fun onDestroy() {
        super.onDestroy()
        if (now === this) now = null
    }

    override fun onActivityResult(what: Int, result: Int, data: Intent?) {
        if (what == Folders.CHOSEN) Folders.hear(applicationContext, data?.data) else super.onActivityResult(what, result, data)
    }

    override fun onStop() {
        super.onStop()
        // Rune has just paused the player and dropped its own message about it.
        Sound.press(Sound.CHECK, 0)
    }

    companion object {
        /** The one on screen, which can ask someone to choose. */
        @Volatile var now: Screen? = null
    }
}

class App : Application() {
    override fun onCreate() {
        super.onCreate()
        System.loadLibrary("acomusic")
        val main = Handler(Looper.getMainLooper())
        thread(isDaemon = true) { while (true) { val now = Now(Sound.next()); main.post { hear(now) } } }
        thread(isDaemon = true) { Speaker.listen() }
        // As many as read files at once, see `local.rs`, and one for whoever presses play meanwhile.
        repeat(5) { thread(isDaemon = true) { Folders.work(this) } }
        thread(isDaemon = true) { while (true) { val left = Saving.next(); main.post { Saving.hear(this, left) } } }
    }

    /**
     * Rune's player asks for the sound by itself, but when a call takes it, it goes quiet and still
     * says it is playing. Without an answer here it doesn't ask, and `Sound` does it instead.
     */
    override fun getSystemService(name: String): Any? = if (name == AUDIO_SERVICE) null else super.getSystemService(name)

    private fun hear(now: Now) {
        Sound.now = now
        val running = Sound.running
        if (running != null) running.show()
        else if (now.on) startForegroundService(Intent(this, Sound::class.java))
    }
}
