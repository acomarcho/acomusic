package dev.acomusic.app

import android.media.AudioAttributes
import android.media.AudioFormat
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
        // Rune's player keeps two of the smallest 16-bit buffers full. Its position is the start of the last packet in
        // there, of 1024 frames.
        val rate = 44100
        val least = AudioTrack.getMinBufferSize(rate, AudioFormat.CHANNEL_OUT_STEREO, AudioFormat.ENCODING_PCM_16BIT)
        val lag = (least * 2 / 4 - 1024) * 1000 / rate
        while (true) { val run = next(lag); thread { play(run) } }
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
            track.play()
            while (fill(run, sound, STEP, track.playbackHeadPosition.toLong() and 0xffffffffL)) {
                sound.rewind()
                check(track.write(sound, sound.capacity(), AudioTrack.WRITE_BLOCKING) == sound.capacity())
            }
        } finally {
            track.release()
        }
    }

    /** All in `phone.rs`. */
    @JvmStatic external fun next(lag: Int): Long
    @JvmStatic external fun rate(run: Long): Int
    @JvmStatic external fun fill(run: Long, to: ByteBuffer, frames: Int, heard: Long): Boolean
    @JvmStatic external fun close(run: Long, broke: Boolean)
}
