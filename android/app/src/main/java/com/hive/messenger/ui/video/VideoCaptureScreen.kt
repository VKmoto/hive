package com.hive.messenger.ui.video

import android.net.Uri
import androidx.camera.core.CameraSelector
import androidx.camera.core.Preview
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.video.FileOutputOptions
import androidx.camera.video.Quality
import androidx.camera.video.QualitySelector
import androidx.camera.video.Recorder
import androidx.camera.video.Recording
import androidx.camera.video.VideoCapture
import androidx.camera.video.VideoRecordEvent
import androidx.camera.view.PreviewView
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.filled.Stop
import androidx.compose.material3.Button
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLifecycleOwner
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import com.hive.messenger.R
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.io.File

/**
 * Экран записи короткого видео (spec §4.3): CameraX [VideoCapture] с
 * [Recorder] и предпросмотром камеры, запись в временный файл,
 * авто-остановка по лимиту 60 с. По завершении файл отдаётся в
 * [onVideoCaptured] вместе с длительностью; при ошибке — [onError],
 * при отмене — [onBack]. Лимиты раздела 4.3 (≤60 с, ≤50 МБ) проверяет
 * ядро ([com.hive.messenger.core.buildVideoMessage]).
 *
 * Запись стартует автоматически при открытии экрана. Разрешение CAMERA
 * проверяется на стороне UI до показа экрана.
 */
private const val MAX_VIDEO_DURATION_MS = 60_000L

/** Состояние записи, разделяемое между DisposableEffect и кнопками UI. */
private class VideoCaptureHolder {
    var recording: Recording? = null
    var cancelled = false
    var startMs = 0L
    var finished = false
}

@Composable
fun VideoCaptureScreen(
    onVideoCaptured: (uri: Uri, durationMs: Long) -> Unit,
    onError: () -> Unit,
    onBack: () -> Unit,
) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val holder = remember { VideoCaptureHolder() }
    val previewView = remember { PreviewView(context) }
    val file = remember {
        try {
            File.createTempFile("roy_video_", ".mp4", context.cacheDir)
        } catch (_: Exception) {
            null
        }
    }

    DisposableEffect(lifecycleOwner, file) {
        var limitJob: Job? = null

        fun finish(success: Boolean) {
            limitJob?.cancel()
            if (holder.finished) return
            holder.finished = true
            val f = file
            if (success && !holder.cancelled && f != null && f.exists() && f.length() > 0) {
                val durationMs =
                    if (holder.startMs > 0) System.currentTimeMillis() - holder.startMs else 0L
                onVideoCaptured(Uri.fromFile(f), durationMs)
            } else {
                f?.delete()
                if (holder.cancelled) onBack() else onError()
            }
        }

        val cameraProviderFuture = ProcessCameraProvider.getInstance(context)
        cameraProviderFuture.addListener({
            if (holder.finished) return@addListener
            val cameraProvider = try {
                cameraProviderFuture.get()
            } catch (_: Exception) {
                finish(false)
                return@addListener
            }

            val preview = Preview.Builder().build().apply {
                setSurfaceProvider(previewView.surfaceProvider)
            }
            val recorder = Recorder.Builder()
                .setQualitySelector(QualitySelector.from(Quality.SD))
                .build()
            val videoCapture = VideoCapture.withOutput(recorder)

            try {
                cameraProvider.unbindAll()
                cameraProvider.bindToLifecycle(
                    lifecycleOwner,
                    CameraSelector.DEFAULT_BACK_CAMERA,
                    preview,
                    videoCapture,
                )
            } catch (_: Exception) {
                finish(false)
                return@addListener
            }

            val target = file
            if (target == null) {
                finish(false)
                return@addListener
            }
            val outputOptions = FileOutputOptions.Builder(target).build()
            val rec = try {
                videoCapture.output
                    .prepareRecording(context, outputOptions)
                    .start(ContextCompat.getMainExecutor(context)) { event ->
                        when (event) {
                            is VideoRecordEvent.Start -> {
                                holder.startMs = System.currentTimeMillis()
                            }
                            is VideoRecordEvent.Finalize -> {
                                finish(!event.hasError())
                            }
                            else -> {}
                        }
                    }
            } catch (_: Exception) {
                null
            }
            if (rec == null) {
                finish(false)
                return@addListener
            }
            holder.recording = rec
            // Авто-остановка по лимиту 60 с (spec §4.3).
            limitJob = CoroutineScope(Dispatchers.Main).launch {
                delay(MAX_VIDEO_DURATION_MS)
                try {
                    holder.recording?.stop()
                } catch (_: Exception) {
                }
            }
        }, ContextCompat.getMainExecutor(context))

        onDispose {
            holder.finished = true
            limitJob?.cancel()
            try {
                holder.recording?.stop()
            } catch (_: Exception) {
            }
        }
    }

    Column(
        modifier = Modifier.fillMaxSize(),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        AndroidView(
            factory = { previewView },
            modifier = Modifier
                .weight(1f)
                .fillMaxWidth(),
        )
        Text(
            text = stringResource(R.string.video_recording_hint),
            style = MaterialTheme.typography.bodyLarge,
            color = MaterialTheme.colorScheme.error,
            modifier = Modifier.padding(vertical = 8.dp),
        )
        Row(
            modifier = Modifier.fillMaxWidth().padding(bottom = 24.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.Center,
        ) {
            IconButton(
                onClick = {
                    // Отмена: останавливаем запись; Finalize-событие удалит
                    // файл и вернёт на экран чата (флаг cancelled).
                    holder.cancelled = true
                    try {
                        holder.recording?.stop()
                    } catch (_: Exception) {
                        holder.finished = true
                        onBack()
                    }
                },
            ) {
                Icon(
                    Icons.AutoMirrored.Filled.ArrowBack,
                    contentDescription = stringResource(R.string.video_cancel_button),
                    modifier = Modifier.size(28.dp),
                )
            }
            Spacer(modifier = Modifier.width(24.dp))
            Button(
                onClick = {
                    // Остановить запись и отправить: Finalize-событие
                    // передаст файл в onVideoCaptured.
                    try {
                        holder.recording?.stop()
                    } catch (_: Exception) {
                        onError()
                    }
                },
            ) {
                Icon(
                    Icons.Filled.Stop,
                    contentDescription = stringResource(R.string.video_stop_button),
                    modifier = Modifier.size(20.dp),
                )
                Spacer(modifier = Modifier.width(8.dp))
                Text(stringResource(R.string.video_stop_button))
            }
        }
    }
}