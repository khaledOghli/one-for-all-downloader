package dev.oneforall.app

import android.app.PictureInPictureParams
import android.content.res.Configuration
import android.graphics.Color
import android.os.Build
import android.os.Bundle
import android.util.Rational
import androidx.activity.ComponentActivity
import androidx.activity.enableEdgeToEdge
import androidx.media3.common.AudioAttributes
import androidx.media3.common.C
import androidx.media3.common.MediaItem
import androidx.media3.common.MediaMetadata
import androidx.media3.common.Player
import androidx.media3.common.VideoSize
import androidx.media3.exoplayer.ExoPlayer
import androidx.media3.ui.PlayerView

/** Plays what was saved, without leaving the app: speed, picture in picture, and it pauses for calls. */
class PlayerActivity : ComponentActivity() {
    private var player: ExoPlayer? = null
    private var view: PlayerView? = null
    private var shape = Rational(16, 9)
    private val hasPicture get() = player?.videoSize?.let { it.width > 0 } == true

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        val uri = intent.data ?: return finish()
        val p = ExoPlayer.Builder(this).build()
        // Pauses for calls and other apps' sound, and when headphones are pulled out.
        p.setAudioAttributes(AudioAttributes.Builder().setUsage(C.USAGE_MEDIA).setContentType(C.AUDIO_CONTENT_TYPE_MOVIE).build(), true)
        p.setHandleAudioBecomingNoisy(true)
        p.setMediaItem(MediaItem.Builder().setUri(uri).setMediaMetadata(MediaMetadata.Builder().setTitle(intent.getStringExtra("title")).build()).build())
        p.addListener(object : Player.Listener {
            override fun onVideoSizeChanged(size: VideoSize) {
                if (size.width > 0 && size.height > 0) shape = Rational(size.width, size.height).coerceForPip()
                pipParams()?.let { if (Build.VERSION.SDK_INT >= 26) setPictureInPictureParams(it) }
            }
        })
        p.prepare()
        p.playWhenReady = true
        player = p
        view = PlayerView(this).apply {
            setBackgroundColor(Color.BLACK)
            keepScreenOn = true
            setShowNextButton(false)
            setShowPreviousButton(false)
            // The settings button holds the speed, from 0.25× to 2×.
            setShowSubtitleButton(true)
            this.player = p
        }
        setContentView(view)
    }

    /** Android allows only shapes between 1:2.39 and 2.39:1. */
    private fun Rational.coerceForPip(): Rational {
        val r = numerator.toDouble() / denominator
        return when { r > 2.39 -> Rational(239, 100); r < 1 / 2.39 -> Rational(100, 239); else -> this }
    }

    private fun pipParams(): PictureInPictureParams? {
        if (Build.VERSION.SDK_INT < 26 || !hasPicture) return null
        val b = PictureInPictureParams.Builder().setAspectRatio(shape)
        if (Build.VERSION.SDK_INT >= 31) b.setAutoEnterEnabled(true).setSeamlessResizeEnabled(true)
        return b.build()
    }

    // Before Android 12 the small window is asked for when the person leaves.
    override fun onUserLeaveHint() {
        super.onUserLeaveHint()
        if (Build.VERSION.SDK_INT in 26..30 && player?.isPlaying == true) pipParams()?.let { enterPictureInPictureMode(it) }
    }

    override fun onPictureInPictureModeChanged(inPip: Boolean, config: Configuration) {
        super.onPictureInPictureModeChanged(inPip, config)
        view?.useController = !inPip
    }

    override fun onStop() {
        super.onStop()
        // Stops when the app goes away, unless it plays in its small window.
        val small = Build.VERSION.SDK_INT >= 24 && isInPictureInPictureMode
        if (!small) player?.pause()
    }

    override fun onDestroy() {
        player?.release()
        player = null
        super.onDestroy()
    }
}
