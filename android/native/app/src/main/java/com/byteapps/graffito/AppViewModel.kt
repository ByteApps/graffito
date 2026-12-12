package com.byteapps.graffito

import android.app.Application
import android.util.Log
import androidx.lifecycle.ViewModel
import androidx.lifecycle.ViewModelProvider
import androidx.lifecycle.viewModelScope
import kotlinx.coroutines.Dispatchers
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
 * views are the defaults until [ready] flips, and nothing here touches the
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

    // Defaults before the first real pull: the fixture-less, empty views.
    private val blank = GraffitoApp.newFixture("terms-accept")
    private val _ui = MutableStateFlow(blank.ui())
    private val _modals = MutableStateFlow<List<Modal>>(emptyList())
    private val _info = MutableStateFlow(blank.info())
    private val _terms = MutableStateFlow(blank.terms())
    private val _onboarding = MutableStateFlow(blank.onboarding())
    private val _entropy = MutableStateFlow(blank.entropySource())
    private val _dice = MutableStateFlow(blank.dice())
    private val _backup = MutableStateFlow(blank.backupWords())
    private val _quiz = MutableStateFlow(blank.quiz())
    private val _import = MutableStateFlow(blank.importKey())
    private val _accounts = MutableStateFlow(blank.accountPicker())

    /** The shell's UI state; `screen` is the current route. */
    val ui: StateFlow<UiView> = _ui
    val openModals: StateFlow<List<Modal>> = _modals
    val info: StateFlow<InfoView> = _info
    val terms: StateFlow<TermsView> = _terms
    val onboarding: StateFlow<OnboardingView> = _onboarding
    val entropySource: StateFlow<EntropySourceView> = _entropy
    val dice: StateFlow<DiceView> = _dice
    val backupWords: StateFlow<BackupWordsView> = _backup
    val quiz: StateFlow<QuizView> = _quiz
    val importKey: StateFlow<ImportKeyView> = _import
    val accountPicker: StateFlow<AccountPickerView> = _accounts

    init {
        blank.close()
        if (testHooksEnabled()) host.authenticateStub = options.authAnswer
        if (!isReal) {
            attach(GraffitoApp.newFixture(options.fixture!!))
        } else {
            start()
        }
    }

    private fun start() {
        viewModelScope.launch(Dispatchers.Default) {
            // The previous app's slot frees when its shell thread exits; a
            // restart or a quick relaunch may see AlreadyRunning for a moment.
            var tries = 0
            while (true) {
                try {
                    val app = GraffitoApp.newReal(AppConfig(dataDir, options.network.takeIf { testHooksEnabled() }), host)
                    attach(app)
                    return@launch
                } catch (e: GraffitoException.AlreadyRunning) {
                    if (++tries > 100) { _failure.value = "Another Graffito session is still shutting down."; return@launch }
                    delay(100)
                } catch (e: Exception) {
                    Log.e(TAG, "newReal failed: ${e.javaClass.simpleName}")
                    _failure.value = "Graffito could not start (${e.javaClass.simpleName})."
                    return@launch
                }
            }
        }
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

    @Synchronized
    override fun changed(sections: List<ViewSection>) = pull(sections.toSet())

    @Synchronized
    private fun pull(s: Set<ViewSection>) {
        val app = _app ?: return
        if (ViewSection.FAILED in s || (isReal && !app.isAlive())) {
            _failure.value = "Graffito stopped unexpectedly."
        }
        if (ViewSection.UI in s) _ui.value = app.ui()
        // The shell derives the open modals from flags on the UI view and may
        // report only Ui, so a Ui change refreshes them too.
        if (ViewSection.UI in s || ViewSection.MODALS in s) _modals.value = app.openModals()
        if (ViewSection.INFO in s) _info.value = app.info()
        if (ViewSection.TERMS in s) _terms.value = app.terms()
        if (ViewSection.ONBOARDING in s) _onboarding.value = app.onboarding()
        if (ViewSection.ENTROPY_SOURCE in s) _entropy.value = app.entropySource()
        if (ViewSection.DICE in s) _dice.value = app.dice()
        if (ViewSection.BACKUP_WORDS in s) _backup.value = app.backupWords()
        if (ViewSection.QUIZ in s) _quiz.value = app.quiz()
        if (ViewSection.IMPORT_KEY in s) _import.value = app.importKey()
        if (ViewSection.ACCOUNT_PICKER in s) _accounts.value = app.accountPicker()
    }

    /** Send a user action to the shell. Returns at once; dropped before the app is up. */
    fun dispatch(action: Action) { _app?.dispatch(action) }

    /** Send a UI-written view field (a text being typed, a toggle). Returns at once. */
    fun input(input: ViewInput) { _app?.setInput(input) }

    /** Fixture mode only (test hooks): replace the state with a named fixture. */
    @Synchronized
    fun loadFixture(name: String) {
        check(testHooksEnabled()) { "fixtures need a test-hooks build" }
        app.loadFixture(name)
        pull(ALL_VIEWS)
    }

    /** After a failure: stop the dead app (it keeps the one-app slot until then) and start again. */
    fun restart() {
        if (!isReal) return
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

    override fun onCleared() = shutdown()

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
