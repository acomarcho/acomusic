package dev.acomusic.app

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.pm.PackageInstaller
import android.os.Build
import android.os.Handler
import android.os.Looper
import java.io.File

/** Hands a new version of the app to Android. It checks that the key is the same one, may ask someone, and ends the app. */
object Updates {
    /** Longer than Android takes to end the app once someone said yes. */
    private const val YES = 10_000L
    private var question: Intent? = null
    private var asked = 0

    /** Android asks someone. In the background its question would never show, so it is kept until they are back. */
    fun ask(question: Intent, job: Int) {
        asked = job
        this.question = question
        Screen.now?.let(::back)
    }

    /** The app is on screen. A question that was open is gone by now, and Android doesn't say when nobody answered it. */
    fun back(screen: Screen) {
        val job = asked
        val open = question
        question = null
        if (open != null) screen.startActivity(open)
        else if (job != 0) Handler(Looper.getMainLooper()).postDelayed({ Folders.answer(job, -1, "") }, YES)
    }

    /** The answer comes to `Installed`, unless it worked: then nobody is left to hear it. */
    fun install(app: Context, path: String, job: Int) {
        val installer = app.packageManager.packageInstaller
        // Left from tries that nobody answered.
        installer.mySessions.forEach { try { installer.abandonSession(it.sessionId) } catch (_: SecurityException) {} }
        val how = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        how.setAppPackageName(app.packageName)
        // Without a question where Android allows that.
        if (Build.VERSION.SDK_INT >= 31) how.setRequireUserAction(PackageInstaller.SessionParams.USER_ACTION_NOT_REQUIRED)
        installer.openSession(installer.createSession(how)).use { session ->
            val file = File(path)
            session.openWrite("acomusic", 0, file.length()).use { out ->
                file.inputStream().use { it.copyTo(out) }
                session.fsync(out)
            }
            val flags = PendingIntent.FLAG_UPDATE_CURRENT or if (Build.VERSION.SDK_INT >= 31) PendingIntent.FLAG_MUTABLE else 0
            val tell = Intent(app, Installed::class.java).putExtra("job", job)
            session.commit(PendingIntent.getBroadcast(app, 0, tell, flags).intentSender)
        }
    }
}

class Installed : BroadcastReceiver() {
    override fun onReceive(app: Context, news: Intent) {
        val job = news.getIntExtra("job", 0)
        when (val status = news.getIntExtra(PackageInstaller.EXTRA_STATUS, PackageInstaller.STATUS_FAILURE)) {
            PackageInstaller.STATUS_PENDING_USER_ACTION -> {
                @Suppress("DEPRECATION") val ask: Intent? = news.getParcelableExtra(Intent.EXTRA_INTENT)
                if (ask != null) Updates.ask(ask, job) else Folders.answer(job, -1, "")
            }
            PackageInstaller.STATUS_SUCCESS -> {}
            // Without words, someone said no.
            PackageInstaller.STATUS_FAILURE_ABORTED -> Folders.answer(job, -1, "")
            else -> Folders.answer(job, -1, "$status ${news.getStringExtra(PackageInstaller.EXTRA_STATUS_MESSAGE)}")
        }
    }
}
