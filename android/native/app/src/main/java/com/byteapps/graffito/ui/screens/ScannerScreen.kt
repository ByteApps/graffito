package com.byteapps.graffito.ui.screens

import android.Manifest
import android.content.pm.PackageManager
import android.util.Size
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.camera.core.CameraSelector
import androidx.camera.core.ImageAnalysis
import androidx.camera.core.Preview
import androidx.camera.core.resolutionselector.ResolutionSelector
import androidx.camera.core.resolutionselector.ResolutionStrategy
import androidx.camera.lifecycle.ProcessCameraProvider
import androidx.camera.view.PreviewView
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Button
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import androidx.core.content.ContextCompat
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.byteapps.graffito.Ids
import uniffi.graffito_ffi.ScanSession
import uniffi.graffito_ffi.ScanStep
import java.util.concurrent.ExecutorService
import java.util.concurrent.Executors
import java.util.concurrent.atomic.AtomicBoolean

/** What the scanner can show: waiting for the answer to the permission prompt, the live camera, or a reason there is none. */
private enum class CameraState { ASKING, DENIED, LIVE, UNAVAILABLE, FAILED }

/**
 * The full-screen QR scanner (`Modal.SCANNING`). It owns the camera and nothing else: every frame's Y plane goes
 * to the Rust [ScanSession], which decodes it and routes the result inside the shell (the decoded text never
 * comes back here). When the scan completes the shell closes this overlay; Cancel (and system back) send
 * `CancelScan` through [onCancel].
 *
 * The camera is optional: with no permission, no camera or a camera that will not open, the screen shows its hint
 * and Cancel only, so the flow still has a way out (and tests can inject a result).
 *
 * @param hint the shell's hint for this scan (`modals.scan_hint`)
 * @param shellProgress the shell's `modals.scan_progress` (animated QR parts reassembled so far)
 * @param newSession makes the session for the scan that is open now; null when there is no app (previews)
 */
@Composable
fun ScannerScreen(
    hint: String,
    shellProgress: Float,
    newSession: () -> ScanSession?,
    onCancel: () -> Unit,
) {
    val context = LocalContext.current
    var state by remember {
        mutableStateOf(
            if (ContextCompat.checkSelfPermission(context, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) CameraState.LIVE
            else CameraState.ASKING,
        )
    }
    val asked = remember { AtomicBoolean(false) }
    val launcher = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { ok ->
        state = if (ok) CameraState.LIVE else CameraState.DENIED
    }
    LaunchedEffect(state) {
        if (state == CameraState.ASKING && asked.compareAndSet(false, true)) launcher.launch(Manifest.permission.CAMERA)
    }
    var frameProgress by remember { mutableFloatStateOf(0f) }
    val progress = maxOf(shellProgress, frameProgress)

    Surface(Modifier.fillMaxSize().testTag(Ids.MODAL_SCANNING), color = Color.Black) {
        Column(Modifier.fillMaxSize().safeDrawingPadding()) {
            Box(Modifier.weight(1f).fillMaxWidth(), contentAlignment = Alignment.Center) {
                if (state == CameraState.LIVE) {
                    CameraPreview(newSession, onProgress = { frameProgress = it }, onUnavailable = { state = it })
                } else {
                    Text(
                        when (state) {
                            CameraState.DENIED -> "Camera access is off. Allow it in the system settings to scan, or cancel and paste instead."
                            CameraState.UNAVAILABLE -> "This device has no camera to scan with. Cancel and paste instead."
                            CameraState.FAILED -> "The camera could not be opened. Cancel and paste instead."
                            else -> "Waiting for camera permission…"
                        },
                        Modifier.padding(24.dp), color = Color.White, textAlign = TextAlign.Center, style = MaterialTheme.typography.bodyLarge,
                    )
                }
            }
            Column(
                Modifier.fillMaxWidth().background(MaterialTheme.colorScheme.surface).padding(16.dp),
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Text(hint, Modifier.fillMaxWidth().testTag(Ids.SCAN_HINT), style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
                if (progress > 0f) LinearProgressIndicator(progress = { progress.coerceIn(0f, 1f) }, Modifier.fillMaxWidth())
                OutlinedButton(onClick = onCancel, Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.CANCEL_SCAN)) { Text("Cancel") }
            }
        }
    }
}

/** The CameraX preview plus the luma analysis that feeds the Rust session. Reports why it cannot run through [onUnavailable]. */
@Composable
private fun CameraPreview(newSession: () -> ScanSession?, onProgress: (Float) -> Unit, onUnavailable: (CameraState) -> Unit) {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val previewView = remember { PreviewView(context).apply { implementationMode = PreviewView.ImplementationMode.COMPATIBLE } }
    val executor: ExecutorService = remember { Executors.newSingleThreadExecutor() }
    val stopped = remember { AtomicBoolean(false) }
    val session = remember { newSession() }
    DisposableEffect(lifecycleOwner, session) {
        var provider: ProcessCameraProvider? = null
        val future = ProcessCameraProvider.getInstance(context)
        future.addListener({
            try {
                val p = future.get()
                provider = p
                val selector = CameraSelector.DEFAULT_BACK_CAMERA
                if (session == null || !p.hasCamera(selector)) {
                    onUnavailable(CameraState.UNAVAILABLE)
                    return@addListener
                }
                val preview = Preview.Builder().build().also { it.surfaceProvider = previewView.surfaceProvider }
                val analysis = ImageAnalysis.Builder()
                    .setBackpressureStrategy(ImageAnalysis.STRATEGY_KEEP_ONLY_LATEST)
                    .setResolutionSelector(
                        ResolutionSelector.Builder()
                            .setResolutionStrategy(ResolutionStrategy(Size(1280, 720), ResolutionStrategy.FALLBACK_RULE_CLOSEST_HIGHER_THEN_LOWER))
                            .build(),
                    )
                    .build()
                analysis.setAnalyzer(executor) { image ->
                    try {
                        if (stopped.get()) return@setAnalyzer
                        // The Y plane is the luma: one byte per pixel, `rowStride` bytes per row.
                        val plane = image.planes[0]
                        val buffer = plane.buffer
                        val bytes = ByteArray(buffer.remaining()).also { buffer.get(it) }
                        // A frame of a key QR is the key: this copy is wiped as soon as Rust has it, and no
                        // frame is kept anywhere (no ImageCapture use case; the preview only draws).
                        val step = try {
                            session.pushFrame(bytes, image.width.toUInt(), image.height.toUInt(), plane.rowStride.toUInt())
                        } finally {
                            bytes.fill(0)
                        }
                        when (step) {
                            is ScanStep.Continue -> onProgress(step.progress)
                            is ScanStep.Done -> stopped.set(true) // the shell closes this screen
                            is ScanStep.Failed -> {
                                stopped.set(true)
                                // "cancelled" is Cancel / back: the screen is already going away.
                                if (step.reason != "cancelled") onUnavailable(CameraState.FAILED)
                            }
                        }
                    } finally {
                        image.close()
                    }
                }
                p.unbindAll()
                p.bindToLifecycle(lifecycleOwner, selector, preview, analysis)
            } catch (e: Exception) {
                onUnavailable(CameraState.FAILED)
            }
        }, ContextCompat.getMainExecutor(context))
        onDispose {
            stopped.set(true)
            provider?.unbindAll()
            executor.shutdown()
        }
    }
    AndroidView(factory = { previewView }, modifier = Modifier.fillMaxSize())
}
