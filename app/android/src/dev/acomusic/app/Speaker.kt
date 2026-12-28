package dev.acomusic.app

import android.media.AudioAttributes
import android.media.AudioFormat
import android.media.AudioTimestamp
import android.media.AudioTrack
import android.os.Process
import java.nio.ByteBuffer
import java.nio.ByteOrder
import kotlin.concurrent.thread

/** Plays the sound that `tuned.rs` makes, at another pitch or speed. Everything else comes from Rune's player. */
object Speaker {
    /** Bytes of a moment in stereo floats, and frames made at once. */
    private const val FRAME = 8
    private const val STEP = 512

    fun listen() {
        while (true) { val run = next(); thread { play(run) } }
    }

    private fun play(run: Long) {
        Process.setThreadPriority(Process.THREAD_PRIORITY_AUDIO)
        var broke = false
        try { speak(run) } catch (_: Exception) { broke = true }
        close(run, broke)
    }

    private fun speak(run: Long) {
        val rate = rate(run)
        val least = AudioTrack.getMinBufferSize(rate, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_FLOAT)
        val track = AudioTrack.Builder()
            .setAudioAttributes(AudioAttributes.Builder()
                .setUsage(AudioAttributes.USAGE_MEDIA).setContentType(AudioAttributes.CONTENT_TYPE_MUSIC).build())
            .setAudioFormat(AudioFormat.Builder()
                .setSampleRate(rate).setEncoding(AudioFormat.ENCODING_PCM_FLOAT).setChannelMask(AudioFormat.CHANNEL_OUT_STEREO).build())
            // A tenth of a second, so changes are heard soon.
            .setBufferSizeInBytes(maxOf(least, rate / 10 * FRAME))
            .build()
        try {
            val sound = ByteBuffer.allocateDirect(STEP * FRAME).order(ByteOrder.nativeOrder())
            val stamp = AudioTimestamp()
            var made = 0L
            // Counted where it leaves the speaker, like Rune's player does, or the two are apart when they change places.
            // Android can't tell that right after the start, and may tell a moment still ahead. A speaker that ran dry plays no more than it got.
            fun heard() = if (track.getTimestamp(stamp)) (stamp.framePosition + (System.nanoTime() - stamp.nanoTime) * rate / 1_000_000_000).coerceIn(0, made)
                else track.playbackHeadPosition.toLong() and 0xffffffffL
            track.play()
            while (fill(run, sound, STEP, heard())) {
                sound.rewind()
                check(track.write(sound, sound.capacity(), AudioTrack.WRITE_BLOCKING) == sound.capacity())
                made += STEP
            }
        } finally {
            track.release()
        }
    }

    /** All in `platform/android.rs`. */
    @JvmStatic external fun next(): Long
    @JvmStatic external fun rate(run: Long): Int
    @JvmStatic external fun fill(run: Long, to: ByteBuffer, frames: Int, heard: Long): Boolean
    @JvmStatic external fun close(run: Long, broke: Boolean)
}
