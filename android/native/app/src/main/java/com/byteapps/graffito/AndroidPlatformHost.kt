package com.byteapps.graffito

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ClipDescription
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.hardware.biometrics.BiometricPrompt
import android.net.Uri
import android.os.CancellationSignal
import android.os.Handler
import android.os.Looper
import android.os.PersistableBundle
import android.os.SystemClock
import android.provider.OpenableColumns
import android.util.Log
import android.webkit.MimeTypeMap
import androidx.annotation.VisibleForTesting
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleOwner
import java.lang.ref.WeakReference
import java.util.concurrent.CompletableFuture
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import uniffi.graffito_ffi.FileFilter
import uniffi.graffito_ffi.PickedContent
import uniffi.graffito_ffi.PickedSecret
import uniffi.graffito_ffi.PlatformHost
import uniffi.graffito_shell.Secret

/**
 * The Android side of the bridge's `PlatformHost` (docs/plans/native-ui-contracts.md,
 * Contract 5). The shell calls every method from its own worker thread, never
 * the main thread, and a call may block on a person: the file pickers and the
 * biometric prompt are launched on the main thread through the attached
 * [MainActivity] and the shell thread waits on a future that the activity
 * result (or the prompt callback) completes. The host outlives the activity
 * (rotation recreates it), so a result that arrives for a recreated activity
 * still completes the one pending request.
 *
 * Logging: only method names and sizes, never clipboard text, file content,
 * file names or the authentication reason.
 */
class AndroidPlatformHost(
    context: Context,
    /** How long the screen lock check may stay open before it counts as denied. Only tests pass another value. */
    private val authTimeoutMs: Long = AUTH_TIMEOUT_MS,
) : PlatformHost {
    private val app = context.applicationContext
    private val main = Handler(Looper.getMainLooper())

    private var activityRef: WeakReference<Activity>? = null
    private var launchOpen: ((Array<String>) -> Unit)? = null
    private var launchCreate: ((String) -> Unit)? = null

    /** Owns the window's FLAG_SECURE: the UI holds it while secure content is composed, the shell's callback is the second source. */
    val secureWindow = com.byteapps.graffito.ui.SecureWindow()
    @Volatile private var pendingOpen: CompletableFuture<Uri?>? = null
    @Volatile private var pendingCreate: CompletableFuture<Uri?>? = null
    @Volatile private var pendingAuth: AuthCheck? = null
    @Volatile private var authCancel: CancellationSignal? = null

    /**
     * Test hook (debug and androidTest builds only, set from an intent extra
     * that is honoured only when the library has test hooks): the answer
     * `authenticate` gives instead of showing a real prompt.
     */
    @Volatile var authenticateStub: Boolean? = null

    /** What the last check said or, with [authenticateStub], would have said (tests); null before the first one. */
    @Volatile internal var lastAuthWords: AuthWords? = null
        private set

    private val _checking = MutableStateFlow(false)

    /** True from the moment a screen lock check is asked for until its answer, however it ends: a control whose tap is waiting for it is disabled. */
    val checking: StateFlow<Boolean> = _checking

    // ---- activity link (main thread) -------------------------------------------

    fun attach(activity: Activity, open: (Array<String>) -> Unit, create: (String) -> Unit) {
        activityRef = WeakReference(activity)
        launchOpen = open
        launchCreate = create
        secureWindow.bind(activity.window)
    }

    fun detach(activity: Activity) {
        if (activityRef?.get() === activity) {
            activityRef = null
            secureWindow.bind(null)
            launchOpen = null
            launchCreate = null
        }
    }

    fun onOpenResult(uri: Uri?) { pendingOpen?.complete(uri) }
    fun onCreateResult(uri: Uri?) { pendingCreate?.complete(uri) }

    /** The app is going away: release any shell thread parked in a host call. */
    fun cancelPending() {
        pendingOpen?.complete(null)
        pendingCreate?.complete(null)
        authCancel?.cancel()
        pendingAuth?.end()
    }

    // ---- clipboard ---------------------------------------------------------------

    /**
     * No exception may cross the UniFFI boundary into the shell thread: any
     * failure (including an Error) answers the contract's "cancelled" value.
     */
    private inline fun <T> guarded(fallback: T, body: () -> T): T = try {
        body()
    } catch (e: Throwable) {
        Log.w(TAG, "host call failed: ${e.javaClass.simpleName}")
        fallback
    }

    private fun clipboard(): ClipboardManager? = app.getSystemService(Context.CLIPBOARD_SERVICE) as? ClipboardManager

    override fun clipboardText(): Secret? = guarded(null) { try {
        val clip = clipboard()?.primaryClip
        val text = if (clip != null && clip.itemCount > 0) clip.getItemAt(0).coerceToText(app)?.toString() else null
        if (text.isNullOrEmpty()) null else Secret(text)
    } catch (e: Exception) {
        Log.w(TAG, "clipboard read failed: ${e.javaClass.simpleName}")
        null
    } }

    override fun setClipboardText(text: String): Boolean = guarded(false) {
        synchronized(clipLock) {
            val ok = putClip(text, token = null)
            // A plain copy replaced any secret clip of ours: nothing is left to expire.
            if (ok) dropSecretClip()
            ok
        }
    }

    /**
     * Marks the clip sensitive (`ClipDescription.EXTRA_IS_SENSITIVE`, honoured
     * on every supported release: API 33, minSdk 34)
     * and expires it after [secretClipTtlMs] (60 s, the Apple paths' expiry):
     * the clip is cleared then if it is still the one written here (a random
     * token in its description says so), never another app's or a later copy.
     *
     * Android 10+ lets only the focused app read the clipboard, so ownership
     * cannot be checked while the app is in the background: an expiry that
     * falls there is carried out when the window next gains focus
     * ([onWindowFocused]). Until then the system's own handling applies (the
     * sensitive flag hides the preview; Android 13+ clears old clips itself).
     */
    override fun setClipboardSecret(text: Secret): Boolean = guarded(false) {
        synchronized(clipLock) {
            val token = java.util.UUID.randomUUID().toString()
            val ok = putClip(text.reveal(), token = token)
            if (ok) {
                secretClipToken = token
                secretClipDue = false
                secretClipDeadline = SystemClock.elapsedRealtime() + secretClipTtlMs
                main.removeCallbacks(expireSecretClip)
                main.postDelayed(expireSecretClip, secretClipTtlMs)
            }
            ok
        }
    }

    /** A non-null [token] marks the clip sensitive and as this app's secret copy. */
    private fun putClip(text: String, token: String?): Boolean = try {
        val clip = ClipData.newPlainText("Graffito", text)
        if (token != null) {
            clip.description.extras = PersistableBundle().apply {
                putBoolean(android.content.ClipDescription.EXTRA_IS_SENSITIVE, true)
                putString(EXTRA_SECRET_CLIP_TOKEN, token)
            }
        }
        clipboard()?.setPrimaryClip(clip) != null
    } catch (e: Exception) {
        Log.w(TAG, "clipboard write failed: ${e.javaClass.simpleName}")
        false
    }

    // ---- secret clip expiry (state guarded by clipLock) -------------------------

    private val clipLock = Any()
    /** The token of the last secret clip written here and not yet expired or replaced. */
    private var secretClipToken: String? = null
    /** Its time is up; it is cleared at the first moment ownership can be checked. */
    private var secretClipDue = false
    /**
     * `elapsedRealtime()` at which the clip's time is up. Unlike the
     * `postDelayed` timer (uptime-based, paused in deep sleep) this clock keeps
     * counting while the device sleeps, so a sleep cannot extend the clip's life.
     */
    private var secretClipDeadline = 0L
    private val expireSecretClip = Runnable { synchronized(clipLock) { secretClipDue = true; expireIfOurs() } }

    /** How long a secret copy stays on the clipboard. A test hook may shorten it; the shipped value is 60 s. */
    @VisibleForTesting
    @Volatile internal var secretClipTtlMs: Long = SECRET_CLIP_TTL_MS

    /** The activity's window gained focus (main thread): carry out an expiry that fell while the app was away. */
    fun onWindowFocused() {
        synchronized(clipLock) {
            if (secretClipToken != null && SystemClock.elapsedRealtime() >= secretClipDeadline) secretClipDue = true
            if (secretClipDue) expireIfOurs()
        }
    }

    private fun dropSecretClip() {
        secretClipToken = null
        secretClipDue = false
        secretClipDeadline = 0L
        main.removeCallbacks(expireSecretClip)
    }

    /** Under [clipLock]. Clears the primary clip only when it still carries our token. */
    private fun expireIfOurs() {
        val token = secretClipToken ?: run { secretClipDue = false; return }
        try {
            val cm = clipboard() ?: return
            val desc = cm.primaryClipDescription
            if (desc == null) {
                // Empty, or a read refused to an app without focus (Android 10+, so always here): only the first is final.
                if (hasFocus()) dropSecretClip()
                return
            }
            if (desc.extras?.getString(EXTRA_SECRET_CLIP_TOKEN) == token) {
                cm.clearPrimaryClip()
                Log.i(TAG, "secret clip expired")
            }
            // Ours and now cleared, or replaced by someone else: either way nothing is left to do.
            dropSecretClip()
        } catch (e: Exception) {
            Log.w(TAG, "clipboard expiry failed: ${e.javaClass.simpleName}")
        }
    }

    private fun hasFocus(): Boolean = activityRef?.get()?.hasWindowFocus() == true

    // ---- files (Storage Access Framework; content, never a path) -----------------

    override fun pickFile(filters: List<FileFilter>): PickedContent? = guarded(null) {
        val (name, bytes) = pick(filters) ?: return@guarded null
        PickedContent(name, bytes)
    }

    override fun pickSecretFile(filters: List<FileFilter>): PickedSecret? = guarded(null) {
        val (name, bytes) = pick(filters) ?: return@guarded null
        val text = String(bytes, Charsets.UTF_8)
        java.util.Arrays.fill(bytes, 0) // no copy of key material is kept here
        PickedSecret(name, Secret(text))
    }

    private fun pick(filters: List<FileFilter>): Pair<String, ByteArray>? {
        val uri = request({ pendingOpen = it }, { pendingOpen = null }) { launch ->
            launchOpen?.invoke(mimeTypes(filters)) ?: launch()
        } ?: return null
        return try {
            val resolver = app.contentResolver
            val name = resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c ->
                if (c.moveToFirst()) c.getString(0) else null
            } ?: "file"
            val bytes = resolver.openInputStream(uri)?.use { readBounded(it, MAX_FILE_BYTES + 1) } ?: return failed("could not open the file")
            if (bytes.size > MAX_FILE_BYTES) return failed("that file is too large")
            name to bytes
        } catch (e: Exception) {
            Log.w(TAG, "pick read failed: ${e.javaClass.simpleName}")
            failed("could not read the file")
        }
    }

    override fun saveFile(suggestedName: String, data: ByteArray): Boolean = guarded(false) { save(suggestedName, data) }

    override fun saveSecretFile(suggestedName: String, data: Secret): Boolean = guarded(false) {
        val bytes = data.reveal().toByteArray(Charsets.UTF_8)
        try { save(suggestedName, bytes) } finally { java.util.Arrays.fill(bytes, 0) }
    }

    private fun save(name: String, data: ByteArray): Boolean {
        val uri = request({ pendingCreate = it }, { pendingCreate = null }) { launch ->
            launchCreate?.invoke(name) ?: launch()
        } ?: return false
        return try {
            app.contentResolver.openOutputStream(uri, "wt")?.use { it.write(data) } ?: return failedBool("could not open the file")
            true
        } catch (e: Exception) {
            Log.w(TAG, "save failed: ${e.javaClass.simpleName}")
            failedBool("could not write the file")
        }
    }

    /**
     * Park the calling (shell) thread on a future the activity result
     * completes. [start] runs on the main thread; when there is no attached
     * activity nothing is launched and the call answers "cancelled".
     */
    private fun request(set: (CompletableFuture<Uri?>) -> Unit, clear: () -> Unit, start: (launch: () -> Unit) -> Unit): Uri? {
        check(Looper.myLooper() != Looper.getMainLooper()) { "host calls run on the shell thread" }
        val future = CompletableFuture<Uri?>()
        set(future)
        val attached = CompletableFuture<Boolean>()
        // A runnable that is still queued when this call gives up must not launch a picker later,
        // whose result would complete a different request: the token says whether it may still run.
        val live = java.util.concurrent.atomic.AtomicBoolean(true)
        main.post {
            if (!live.get()) return@post
            var launched = true
            try {
                start { launched = false }
            } catch (e: ActivityNotFoundException) {
                launched = false
            } catch (e: IllegalStateException) {
                launched = false
            } catch (e: Throwable) {
                Log.w(TAG, "picker launch failed: ${e.javaClass.simpleName}")
                launched = false
            }
            attached.complete(launched)
        }
        return try {
            if (!attached.get(5, TimeUnit.SECONDS)) null else future.get()
        } catch (e: Throwable) {
            null
        } finally {
            live.set(false)
            clear()
        }
    }

    private fun mimeTypes(filters: List<FileFilter>): Array<String> {
        val map = MimeTypeMap.getSingleton()
        val types = filters.flatMap { it.extensions }.map { map.getMimeTypeFromExtension(it.trimStart('.').lowercase()) }
        // An extension the system does not know (.psbt, .json on some images)
        // would hide the file in the picker: fall back to every file.
        return if (types.isEmpty() || types.any { it == null }) arrayOf("*/*") else types.filterNotNull().distinct().toTypedArray()
    }

    /** At most [limit] bytes of [input] (InputStream.readNBytes(int) is API 33; minSdk is 34). */
    private fun readBounded(input: java.io.InputStream, limit: Int): ByteArray = input.readNBytes(limit)

    private fun failed(msg: String): Nothing? { notify(msg); return null }
    private fun failedBool(msg: String): Boolean { notify(msg); return false }
    private fun notify(msg: String, length: Int = android.widget.Toast.LENGTH_SHORT) =
        main.post { android.widget.Toast.makeText(app, msg, length).show() }

    // ---- links and about --------------------------------------------------------

    override fun openUrl(url: String): Boolean = guarded(false) { try {
        val uri = Uri.parse(url)
        if (uri.scheme?.lowercase() !in setOf("https", "http", "mailto")) false
        else {
            app.startActivity(Intent(Intent.ACTION_VIEW, uri).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            true
        }
    } catch (e: Exception) {
        Log.w(TAG, "open url failed: ${e.javaClass.simpleName}")
        false
    } }

    @Suppress("DEPRECATION")
    private fun packageInfo() = app.packageManager.getPackageInfo(app.packageName, 0)

    override fun appVersion(): String? = try { packageInfo().versionName?.takeIf { it.isNotEmpty() } } catch (e: Throwable) { null }

    override fun buildNumber(): String? = try { packageInfo().longVersionCode.toString() } catch (e: Throwable) { null }

    /** 2 on a phone-width window, 3 once there is room (the shell clamps to 2..3). */
    override fun wordColumns(): Int = guarded(2) { if (app.resources.configuration.screenWidthDp >= 600) 3 else 2 }

    // ---- authentication ----------------------------------------------------------

    /**
     * The user-presence check for the keychain's gated loads (restore, reveal).
     * Same shape as the Slint app's `BiometricBridge`: the framework
     * `BiometricPrompt`, a title that says what it is for ([authWords]), a
     * 60 s timeout, and denial as the default for every failure. One
     * difference: the device PIN/pattern/password is accepted too (the Slint
     * prompt only offers a Cancel button), so a phone with no biometric
     * enrolled can still restore its key.
     *
     * The shell only learns "not authenticated" and calls it a cancel, so a
     * prompt that could not be shown, timed out or ended with an error says why
     * here ([authNotice]); a person's own cancel stays quiet.
     */
    override fun authenticate(reason: String): Boolean = guarded(false) { authenticateImpl(reason) }

    private fun authenticateImpl(reason: String): Boolean {
        val words = authWords(reason)
        lastAuthWords = words
        authenticateStub?.let { return it }
        check(Looper.myLooper() != Looper.getMainLooper()) { "host calls run on the shell thread" }
        val check = AuthCheck()
        val signal = CancellationSignal()
        pendingAuth = check
        authCancel = signal
        _checking.value = true
        main.post {
            if (check.isOver()) return@post
            try {
                val executor = java.util.concurrent.Executor { it.run() }
                val builder = BiometricPrompt.Builder(activityRef?.get() ?: app)
                    .setTitle(words.title)
                words.subtitle?.let { builder.setSubtitle(it) }
                val callback = object : BiometricPrompt.AuthenticationCallback() {
                    override fun onAuthenticationSucceeded(result: BiometricPrompt.AuthenticationResult) { check.succeed() }
                    override fun onAuthenticationError(errorCode: Int, errString: CharSequence?) {
                        if (check.end()) authProblem(errorCode, signal)?.let { notify(it, android.widget.Toast.LENGTH_LONG) }
                    }
                }
                builder.setAllowedAuthenticators(
                    android.hardware.biometrics.BiometricManager.Authenticators.BIOMETRIC_STRONG or
                        android.hardware.biometrics.BiometricManager.Authenticators.DEVICE_CREDENTIAL,
                )
                builder.build().authenticate(signal, executor, callback)
            } catch (e: Throwable) {
                Log.w(TAG, "biometric prompt failed: ${e.javaClass.simpleName}")
                if (check.end()) notify(AUTH_NOT_SHOWN, android.widget.Toast.LENGTH_LONG)
            }
        }
        try {
            if (!check.await(authTimeoutMs)) {
                // Before the cancel: the prompt's own error for it must find the check already over.
                val speak = check.expire()
                signal.cancel()
                // On the main thread, where the activity and its state live.
                if (speak) main.post { if (inForeground()) notify(AUTH_TIMED_OUT, android.widget.Toast.LENGTH_LONG) }
                return false
            }
        } catch (e: InterruptedException) {
            Thread.currentThread().interrupt(); check.end(); signal.cancel(); return false
        } finally {
            pendingAuth = null; authCancel = null; _checking.value = false
        }
        return check.granted()
    }

    /**
     * One check's outcome. The first answer decides and is the only one that may speak; our own limit ends the check
     * as denied whatever came before it, and nothing after the end can grant.
     */
    internal class AuthCheck {
        private enum class State { PENDING, GRANTED, DENIED }
        private val state = java.util.concurrent.atomic.AtomicReference(State.PENDING)
        private val answered = CountDownLatch(1)

        fun succeed() { if (state.compareAndSet(State.PENDING, State.GRANTED)) answered.countDown() }
        /** Ends the check as denied; true when this call ended it, so its caller may say why. */
        fun end(): Boolean = state.compareAndSet(State.PENDING, State.DENIED).also { if (it) answered.countDown() }
        /** The limit has passed: denied, even over a success that came in just now; true when no denial came first. */
        fun expire(): Boolean = (state.getAndSet(State.DENIED) != State.DENIED).also { answered.countDown() }
        /** False when nobody answered within [ms]. */
        fun await(ms: Long): Boolean = answered.await(ms, TimeUnit.MILLISECONDS)
        fun isOver(): Boolean = state.get() != State.PENDING
        fun granted(): Boolean = state.get() == State.GRANTED
    }

    /** What to tell the user about a prompt error ([authNotice]); [signal] is the one that call passed to its own prompt. */
    private fun authProblem(errorCode: Int, signal: CancellationSignal): String? {
        val notice = authNotice(
            errorCode,
            ownCancel = signal.isCanceled,
            foreground = inForeground(),
            deviceSecure = app.getSystemService(android.app.KeyguardManager::class.java)?.isDeviceSecure != false,
        )
        if (notice != null) Log.w(TAG, "biometric prompt error $errorCode")
        return notice
    }

    /** Whether the attached activity is resumed. Not [hasFocus]: the system prompt takes the window focus. */
    private fun inForeground(): Boolean =
        (activityRef?.get() as? LifecycleOwner)?.lifecycle?.currentState?.isAtLeast(Lifecycle.State.RESUMED) == true

    // ---- secure screen -----------------------------------------------------------

    override fun setSecureScreen(on: Boolean) = guarded(Unit) {
        main.post { secureWindow.setShell(on) }
        Unit
    }

    /** Whether the attached window currently carries FLAG_SECURE (tests). */
    fun isWindowSecure(): Boolean = secureWindow.isSecure()

    /** The words on the system prompt. */
    internal data class AuthWords(val title: String, val subtitle: String?)

    internal companion object {
        /**
         * The reasons the shell gives when the prompt opens the wallet: at launch and from Welcome, and when an action
         * needs the key again. Copies of the shell's texts, since the bridge passes nothing else; AuthWordsTest
         * compares them with its sources.
         */
        val UNLOCK_REASONS = setOf("unlock your Graffito identity", "Unlock your wallet")
        /** The reason before "Ask to unlock" is turned off (graffito-shell/src/copy.rs). */
        const val ASK_TO_UNLOCK_OFF_REASON = "Turn off asking to unlock"
        /** The reason before a new key replaces the saved one (same file). */
        const val REPLACE_KEY_REASON = "Replace your saved key"
        /** The reason before the saved keys are erased (same file). */
        const val ERASE_KEYS_REASON = "Remove your keys"
        /** The reasons before the saved quantum key is replaced or removed (same file). */
        const val REPLACE_QUANTUM_REASON = "Replace your quantum key"
        const val REMOVE_QUANTUM_REASON = "Remove your quantum key"

        /** What the prompt says for the shell's [reason]. The known ones need no second line; any other reason is one. */
        fun authWords(reason: String): AuthWords = when (reason) {
            in UNLOCK_REASONS -> AuthWords("Unlock Graffito", null)
            ASK_TO_UNLOCK_OFF_REASON, REPLACE_KEY_REASON, ERASE_KEYS_REASON, REPLACE_QUANTUM_REASON, REMOVE_QUANTUM_REASON -> AuthWords(reason, null)
            else -> AuthWords("Reveal secret", reason)
        }

        /** Shown when the system refused or failed to open the screen lock check. */
        const val AUTH_NOT_SHOWN = "Couldn't open the screen lock check. Try again."
        /** Shown when there is no PIN, pattern, password or biometric to check. */
        const val AUTH_NO_SCREEN_LOCK = "Set up a screen lock on this device, then try again."
        /** Shown when the check failed with an error that can also end a prompt that was already up. */
        const val AUTH_NOT_FINISHED = "The screen lock check didn't finish. Try again."
        /** Shown, with the app on screen, when nobody answered the check in time, whether the system or our own limit ([AUTH_TIMEOUT_MS]) ended it. */
        const val AUTH_TIMED_OUT = "The screen lock check timed out. Try again."
        /**
         * Shown after too many failed tries. A permanent lockout does not end by waiting, only by unlocking the device
         * with its PIN, pattern or password; that ends a short one too, so this is true for both.
         */
        const val AUTH_LOCKED_OUT = "Too many tries. Lock and unlock this device, then try again."

        /**
         * The notice for a prompt error, or null to stay quiet: the user cancelled, or it was cancelled by
         * us ([ownCancel]; our own time limit speaks for itself), or it was cancelled or timed out with the app off
         * the screen. The system sends the same CANCELED when the sensor is busy, and then the tap must not seem to do nothing. No notice ever means "authenticated".
         * (A cancel button's own code does not occur: with the device credential allowed there is no such button.)
         */
        fun authNotice(errorCode: Int, ownCancel: Boolean, foreground: Boolean, deviceSecure: Boolean): String? {
            val notShown = if (deviceSecure) AUTH_NOT_SHOWN else AUTH_NO_SCREEN_LOCK
            val notFinished = if (deviceSecure) AUTH_NOT_FINISHED else AUTH_NO_SCREEN_LOCK
            return when (errorCode) {
                BiometricPrompt.BIOMETRIC_ERROR_USER_CANCELED -> null
                BiometricPrompt.BIOMETRIC_ERROR_TIMEOUT -> if (ownCancel || !foreground) null else AUTH_TIMED_OUT
                BiometricPrompt.BIOMETRIC_ERROR_CANCELED -> if (ownCancel || !foreground) null else notFinished
                BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT,
                BiometricPrompt.BIOMETRIC_ERROR_LOCKOUT_PERMANENT -> AUTH_LOCKED_OUT
                // Known before a prompt opens.
                BiometricPrompt.BIOMETRIC_ERROR_HW_NOT_PRESENT,
                BiometricPrompt.BIOMETRIC_ERROR_NO_BIOMETRICS,
                BiometricPrompt.BIOMETRIC_ERROR_NO_DEVICE_CREDENTIAL -> notShown
                else -> notFinished
            }
        }

        private const val TAG = "GraffitoHost"
        /** Our own description extra: which secret copy a clip is (a random token, not the secret). */
        private const val EXTRA_SECRET_CLIP_TOKEN = "com.byteapps.graffito.extra.SECRET_CLIP_TOKEN"
        /** Same as the Apple paths' secret clipboard expiry (`SECRET_CLIPBOARD_TTL_SECS`, `SecretClipboard.ttl`). */
        private const val SECRET_CLIP_TTL_MS = 60_000L
        private const val MAX_FILE_BYTES = 16 * 1024 * 1024
        private const val AUTH_TIMEOUT_MS = 60_000L
    }
}
