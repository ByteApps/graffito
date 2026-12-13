package com.byteapps.graffito

import android.app.Application
import android.util.Log
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.launch
import uniffi.graffito_ffi.AppConfig
import uniffi.graffito_ffi.AppListener
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_ffi.GraffitoException
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_ffi.testHooksEnabled
import com.byteapps.graffito.ui.ScreenViews
import uniffi.graffito_shell.AccountPickerView
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.BackupWordsView
import uniffi.graffito_shell.DiceView
import uniffi.graffito_shell.EntropySourceView
import uniffi.graffito_shell.ImportKeyView
import uniffi.graffito_shell.InfoView
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.OnboardingView
import uniffi.graffito_shell.QuizView
import uniffi.graffito_shell.TermsView
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/**
 * How the view model starts its app. [fixture] and the test-hook fields are
 * honoured only when the library was built with test hooks.
 */
data class StartOptions(
    val fixture: String? = null,
    /** Test hook: app data directory for a real app (default: the app's `filesDir`, the Slint app's directory). */
    val dataDir: String? = null,
    /** Test hook: network override for a real app (`regtest`, ...). `null` keeps the saved/default network. */
    val network: String? = null,
    /** Test hook: the answer `PlatformHost.authenticate` gives instead of showing a prompt. */
    val authAnswer: Boolean? = null,
)

/**
 * Owns the one Rust-owned [GraffitoApp] and publishes its views as value
 * types. Rust calls [changed] on its own thread (never with a lock held);
 * only the sections named are re-read, so a text field re-reads its section
 * on every `changed` (Contract 5's input conflict rule). Reads and publishes
 * happen under one monitor so snapshots cannot land out of order.
 *
 * Fixture mode ([StartOptions.fixture], test hooks only): the app is created
 * at once on a named fixture. Real mode: `GraffitoApp.newReal` runs off the
 * main thread (it may have to wait for the previous app's slot to free),
 * the views are null until [ready] flips, and nothing here touches the
 * keychain or shows a prompt. [shutdown] is called from [onCleared], i.e. when
 * the activity is finished, never on a configuration change (the view model
 * survives rotation).
 */
class AppViewModel(application: Application, private val options: StartOptions) : ViewModel(), AppListener {
    val host = AndroidPlatformHost(application)
    private val dataDir = options.dataDir?.takeIf { testHooksEnabled() } ?: application.filesDir.absolutePath

    @Volatile private var _app: GraffitoApp? = null
    val app: GraffitoApp get() = checkNotNull(_app) { "the app is not started yet" }
    val isReal: Boolean = !(options.fixture != null && testHooksEnabled())

    private val _ready = MutableStateFlow(false)
    private val _failure = MutableStateFlow<String?>(null)

    /** True once the app exists and the first views are published. */
    val ready: StateFlow<Boolean> = _ready

    /** A message when the app could not start or died (`ViewSection.FAILED`, `isAlive == false`). */
    val failure: StateFlow<String?> = _failure

    // One snapshot of every view; null until the app exists and has been read once
    // (no fixture app is built for defaults: release code has no fixtures).
    private val _views = MutableStateFlow<ScreenViews?>(null)

    /**
     * Every route this model has shown, in order, one entry per change (a test surface: a screen
     * that only exists between two publishes would still show here, a StateFlow could conflate it).
     */
    val routeTrace: MutableList<uniffi.graffito_shell.Route> = java.util.concurrent.CopyOnWriteArrayList()

    /** The latest input of each kind that the shell has not applied yet: (number, input). Guarded by this model's monitor. */
    private val pendingInputs = LinkedHashMap<kotlin.reflect.KClass<out ViewInput>, Pair<Long, ViewInput>>()
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    /** The shell's current views as value types; `ui.screen` is the current route. */
    val views: StateFlow<ScreenViews?> = _views

    // Start guard: one loop at a time, and nothing created after onCleared() survives.
    private val lock = Any()
    private var generation = 0
    private var cleared = false
    private var startJob: Job? = null

    init {
        if (testHooksEnabled()) host.authenticateStub = options.authAnswer
        if (!isReal) {
            attach(GraffitoApp.newFixture(options.fixture!!))
        } else {
            start()
        }
    }

    private fun start() {
        val gen = synchronized(lock) {
            if (cleared) return
            startJob?.cancel()
            ++generation
        }
        startJob = viewModelScope.launch(Dispatchers.Default) {
            // The previous app's slot frees when its shell thread exits; a
            // restart or a quick relaunch may see AlreadyRunning for a moment.
            var tries = 0
            while (true) {
                try {
                    val app = GraffitoApp.newReal(AppConfig(dataDir, options.network.takeIf { testHooksEnabled() }), host)
                    attachIfCurrent(app, gen)
                    return@launch
                } catch (e: GraffitoException.AlreadyRunning) {
                    if (++tries > 100) { _failure.value = "Another Graffito session is still shutting down."; return@launch }
                    delay(100)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.e(TAG, "newReal failed: ${e.javaClass.simpleName}")
                    _failure.value = "Graffito could not start (${e.javaClass.simpleName})."
                    return@launch
                }
            }
        }
    }

    /**
     * An app finished starting: keep it only if this model is still alive and
     * this is the latest start; otherwise stop it at once so it never holds
     * the one-app-per-process slot.
     */
    private fun attachIfCurrent(app: GraffitoApp, gen: Int) {
        // The check and the assignment are one step under the lock that onCleared() takes, so
        // either this sees the model cleared, or onCleared() sees the app and shuts it down.
        val keep = synchronized(lock) { (!cleared && gen == generation).also { if (it) _app = app } }
        if (!keep) {
            runCatching { app.shutdown() }; runCatching { app.close() }
            return
        }
        attach(app)
    }

    private fun attach(app: GraffitoApp) {
        _app = app
        // Subscribe first, then re-pull, so a change between the initial
        // reads and the subscription is not lost. A real app also replays its
        // current state to a late subscriber.
        app.subscribe(this)
        pull(ALL_VIEWS)
        _ready.value = true
    }

    /**
     * A section changed (called on the shell's thread). The read happens on the MAIN thread, after this
     * call has returned, counter first (see [pull]):
     *  - Contract 5: the shell records its own write to a UI-written field as acknowledged only when a
     *    read happens AFTER the driver recorded it, and a read made inside this call can come too early;
     *    the user's next edit would then be rejected as an "unseen shell write".
     *  - The views are Compose state, so they are published from the main thread only. Published from the
     *    shell's thread, a collector can be resumed inline there (the Compose test clock does), and the
     *    composition's disposals then run off the main thread and throw, which left the screen frozen and
     *    the activity's own back handler taking the next back press.
     */
    override fun changed(sections: List<ViewSection>) {
        val set = sections.toSet()
        main.post { synchronized(this) { pull(set) } }
    }

    @Synchronized
    private fun pull(s: Set<ViewSection>) {
        val app = _app ?: return
        if (ViewSection.FAILED in s || (isReal && !app.isAlive())) {
            _failure.value = "Graffito stopped unexpectedly."
        }
        // Contract 5, "Input sequence": the count of processed inputs is read FIRST, then the
        // sections. A publish in between only makes a view newer than its count (the safe
        // direction). Each section keeps the count it was read under: a field adopts a snapshot
        // only when that count has reached the number of its own latest input.
        val applied = app.inputsApplied().toLong()
        pendingInputs.values.removeAll { it.first <= applied }
        val cur = _views.value
        val appliedBySection = HashMap(cur?.applied ?: emptyMap())
        fun <T> pick(section: ViewSection, old: T?, read: () -> T): T =
            if (section in s || old == null) { appliedBySection[section] = applied; read() } else old
        // The shell derives the open modals from flags on the UI view and may
        // report only Ui, so a Ui change refreshes them too.
        val fresh = ScreenViews(
            ui = pick(ViewSection.UI, cur?.ui) { app.ui() },
            modals = if (ViewSection.UI in s || ViewSection.MODALS in s || cur == null) app.openModals() else cur.modals,
            info = pick(ViewSection.INFO, cur?.info) { app.info() },
            terms = pick(ViewSection.TERMS, cur?.terms) { app.terms() },
            onboarding = pick(ViewSection.ONBOARDING, cur?.onboarding) { app.onboarding() },
            entropySource = pick(ViewSection.ENTROPY_SOURCE, cur?.entropySource) { app.entropySource() },
            dice = pick(ViewSection.DICE, cur?.dice) { app.dice() },
            backupWords = pick(ViewSection.BACKUP_WORDS, cur?.backupWords) { app.backupWords() },
            quiz = pick(ViewSection.QUIZ, cur?.quiz) { app.quiz() },
            importKey = pick(ViewSection.IMPORT_KEY, cur?.importKey) { app.importKey() },
            accountPicker = pick(ViewSection.ACCOUNT_PICKER, cur?.accountPicker) { app.accountPicker() },
            home = pick(ViewSection.HOME, cur?.home) { app.home() },
            note = pick(ViewSection.NOTE, cur?.note) { app.note() },
            activity = pick(ViewSection.ACTIVITY, cur?.activity) { app.activity() },
            notebooks = pick(ViewSection.NOTEBOOKS, cur?.notebooks) { app.notebooks() },
            publicKeys = pick(ViewSection.PUBLIC_KEYS, cur?.publicKeys) { app.publicKeys() },
            modalsView = pick(ViewSection.MODALS, cur?.modalsView) { app.modals() },
            applied = appliedBySection,
        )
        // A field's own latest input the shell has not processed yet outranks a snapshot read before
        // it (the same rule as the screen's field): keep the model's copy of it.
        _views.value = pendingInputs.values.fold(fresh) { v, p -> v.withInput(p.second) }
            .also { v -> if (routeTrace.lastOrNull() != v.ui.screen) routeTrace.add(v.ui.screen) }
    }


    /**
     * Re-read [section] now. A read acknowledges the shell's writes to that section's UI-written
     * fields (Contract 5): the shell clears the entropy salt when a create flow ends, without a
     * notification this model could rely on, and rejects the next `EntropySalt` input until the
     * section has been read.
     */
    @Synchronized
    fun reread(section: ViewSection) { if (_app != null) pull(setOf(section)) }

    /** Send a user action to the shell. Returns at once; dropped before the app is up. */
    fun dispatch(action: Action) { _app?.dispatch(action) }

    /** Send a UI-written view field (a text being typed, a toggle). Returns at once with the input's sequence number (0: nothing was queued). */
    @Synchronized
    fun input(input: ViewInput): Long {
        val app = _app ?: return 0L
        // The shell does not echo a UI write, so this model's own copy of the
        // field changes with it: a recreated composition (rotation, a theme
        // switch) then shows what the shell holds. Done under the same monitor
        // as pull(), before the call, so a later shell rewrite always wins.
        _views.value = _views.value?.withInput(input)
        val n = app.setInput(input).toLong()
        if (n > 0) pendingInputs[input::class] = n to input
        return n
    }

    /** Fixture mode only (test hooks): replace the state with a named fixture. */
    @Synchronized
    fun loadFixture(name: String) {
        check(testHooksEnabled()) { "fixtures need a test-hooks build" }
        app.loadFixture(name)
        synchronized(this) { pendingInputs.clear() }
        pull(ALL_VIEWS)
    }

    /** After a failure: stop the dead app (it keeps the one-app slot until then) and start again. */
    fun restart() {
        if (!isReal || startJob?.isActive == true) return
        shutdown()
        _failure.value = null
        _ready.value = false
        start()
    }

    private fun shutdown() {
        host.cancelPending()
        _app?.let { runCatching { it.shutdown() }; runCatching { it.close() } }
        _app = null
    }

    override fun onCleared() {
        synchronized(lock) { cleared = true; generation++ }
        startJob?.cancel()
        shutdown()
    }

    class Factory(private val application: Application, private val options: StartOptions) : ViewModelProvider.Factory {
        @Suppress("UNCHECKED_CAST")
        override fun <T : ViewModel> create(modelClass: Class<T>): T = AppViewModel(application, options) as T
    }

    private companion object {
        const val TAG = "Graffito"

        /** Every section that is a view (FAILED is a signal, not a view). */
        val ALL_VIEWS: Set<ViewSection> = ViewSection.values().toSet() - ViewSection.FAILED
    }
}
