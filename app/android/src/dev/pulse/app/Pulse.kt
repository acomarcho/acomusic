package dev.pulse.app

import android.app.Application
import android.content.Intent
import android.os.Handler
import android.os.Looper
import dev.rune.RuneActivity
import kotlin.concurrent.thread

/** What is playing, as `phone.rs` writes it. */
class Now(line: String) {
    private val parts = line.split("\n")
    val on = parts[0] == "true"
    val loading = parts[1] == "true"
    val at = parts[2].toLong()
    val length = parts[3].toLong()
    val title = parts[4]
    val artist = parts[5]
    val art = parts[6]
}

class Screen : RuneActivity() {
    override fun onStop() {
        super.onStop()
        // Rune has just paused the player and dropped its own message about it.
        Sound.press(Sound.CHECK, 0)
    }
}

class Pulse : Application() {
    override fun onCreate() {
        super.onCreate()
        System.loadLibrary("pulse")
        val main = Handler(Looper.getMainLooper())
        thread(isDaemon = true) { while (true) { val now = Now(Sound.next()); main.post { hear(now) } } }
    }

    private fun hear(now: Now) {
        Sound.now = now
        val running = Sound.running
        if (running != null) running.show()
        else if (now.on) startForegroundService(Intent(this, Sound::class.java))
    }
}
