package com.byteapps.graffito

import android.app.Application
import android.app.KeyguardManager
import android.content.pm.ApplicationInfo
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
    /** Test hook: forces the "Block screenshots" setting on or off (fixture apps never apply a settings action). `null` reads the setting. */
    val blockScreenshots: Boolean? = null,
    /** Test hook: forces what the app says about being able to ask to unlock. `null` asks the device; a fixture app then says no. */
    val canAskToUnlock: Boolean? = null,
)

/**
 * What the start says about the screen lock, given the phone's answer (null: it gave none). The start has to say
 * something, and then it says yes: a no would open the saved key, and replace or erase it, without the check, while a
 * yes at worst shows a prompt that fails and leaves the key alone, until a return has an answer.
 */
internal fun canAskAtStart(phoneSays: Boolean?): Boolean = phoneSays ?: true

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
 * keychain or shows a prompt (the shell may ask to unlock after its first views). [shutdown] is called from [onCleared], i.e. when
 * the activity is finished, never on a configuration change (the view model
 * survives rotation).
 */
class AppViewModel(private val application: Application, private val options: StartOptions) : ViewModel(), AppListener {
    val host = AndroidPlatformHost(application)
    private val dataDir = options.dataDir?.takeIf { testHooksEnabled() } ?: application.filesDir.absolutePath
    /** Settings → "Block screenshots" when no choice is saved: on in a release build, off in a debuggable one. */
    private val blockScreenshotsDefault = blockScreenshotsDefaultFor(
        debuggable = (application.applicationInfo.flags and ApplicationInfo.FLAG_DEBUGGABLE) != 0,
    )

    @Volatile private var _app: GraffitoApp? = null
    val app: GraffitoApp get() = checkNotNull(_app) { "the app is not started yet" }

    /** Up here because the init block below may already call it. */
    internal val leaving = LeavingTheApp({ _app }, ::canAskNow, { Log.i(TAG, it) })

    /** A session for the scan that is open now (the scanner screen's camera frames go to it); null before the app starts. */
    fun scanSession(): uniffi.graffito_ffi.ScanSession? = _app?.scanSession()
    val isReal: Boolean = !(options.fixture != null && testHooksEnabled())

    /** Test hooks only: the forced "Block screenshots" value ([StartOptions.blockScreenshots]); null in every other build. */
    val blockScreenshotsOverride: Boolean? = options.blockScreenshots?.takeIf { testHooksEnabled() }

    /** Test hook: [StartOptions.canAskToUnlock]; a test can change it, as a screen lock added or removed. Counts only in an instrumented run. */
    @Volatile internal var canAskOverride: Boolean? = options.canAskToUnlock
        get() = field?.takeIf { testHooksEnabled() && InstrumentedRun.active }
    private val _canAskToUnlock = MutableStateFlow(canAskOverride ?: false)

    /**
     * What the running app was last told (`AppConfig.canAskToUnlock` at the start, then `UiAction.SetCanAskToUnlock` at
     * every return): Settings shows "Ask to unlock" only then.
     */
    val canAskToUnlock: StateFlow<Boolean> = _canAskToUnlock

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

    /**
     * The latest input of each kind that the shell has not applied yet: (number, input). Main thread only,
     * like every write of the published state.
     */
    private val pendingInputs = LinkedHashMap<kotlin.reflect.KClass<out ViewInput>, Pair<Long, ViewInput>>()
    private val main = android.os.Handler(android.os.Looper.getMainLooper())

    /** One read of the shell's views, immutable once built: what is posted to the main thread for publishing. */
    private class Snapshot(val epoch: Int, val seq: Long, val views: ScreenViews, val applied: Long, val failed: Boolean, val sections: Set<ViewSection>)

    // Reading. [readLock] makes a read and its sequence number one step, so snapshots are numbered in
    // the order they were read; [lastRead] is the base a partial read is merged onto.
    private val readLock = Any()
    private var lastRead: ScreenViews? = null
    private var readSeq = 0L

    /** Main thread only: the newest snapshot published (an older one arriving later is dropped) and the app's epoch (a snapshot of a stopped app is dropped). */
    private var publishedSeq = 0L
    /** Main thread only: sections of snapshots dropped as stale, carried into the next published snapshot's change counts. */
    private val droppedSections = HashSet<ViewSection>()
    @Volatile private var epoch = 0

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
        // Read at every start: a screen lock can be added or removed between two of them. Without one the prompt
        // always fails, so the shell must not be told that it can ask.
        val canAsk = canAskAtStart(screenLockNow())
        _canAskToUnlock.value = canAsk
        startJob = viewModelScope.launch(Dispatchers.Default) {
            // The previous app's slot frees when its shell thread exits; a
            // restart or a quick relaunch may see AlreadyRunning for a moment.
            var tries = 0
            while (true) {
                try {
                    val app = GraffitoApp.newReal(
                        AppConfig(dataDir, options.network.takeIf { testHooksEnabled() }, blockScreenshotsDefault, canAskToUnlock = canAsk, asksImportQuestions = true), host,
                    )
                    attachIfCurrent(app, gen)
                    return@launch
                } catch (e: GraffitoException.AlreadyRunning) {
                    if (++tries > 100) { onMain { _failure.value = "Another Graffito session is still shutting down." }; return@launch }
                    delay(100)
                } catch (e: CancellationException) {
                    throw e
                } catch (e: Exception) {
                    Log.e(TAG, "newReal failed: ${e.javaClass.simpleName}")
                    onMain { _failure.value = "Graffito could not start (${e.javaClass.simpleName})." }
                    return@launch
                }
            }
        }
    }

    /** Whether the phone has a PIN, pattern or password now; null when it gives no answer. */
    private fun screenLockNow(): Boolean? =
        canAskOverride ?: application.getSystemService(KeyguardManager::class.java)?.isDeviceSecure

    /** What to tell the running app about it (main thread); null, and nothing changes, without an answer and for a fixture app. */
    private fun canAskNow(): Boolean? = if (isReal) screenLockNow()?.also { _canAskToUnlock.value = it } else null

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
        // Subscribe first, then read, so a change between the initial reads and the subscription is
        // not lost. A real app also replays its current state to a late subscriber.
        app.subscribe(this)
        val snap = read(ALL_VIEWS)
        // Every write of published state goes through the main thread, in this order: views, then ready.
        val first = { publish(snap); _ready.value = true; leaving.appReady() }
        if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) first() else post(first)
    }

    /**
     * A section changed (called on the shell's thread). The sections are read HERE, on the calling
     * thread, inside the callback, counter first (see [read]); only the finished, immutable snapshot is
     * posted to the main thread, which publishes it and never reads again:
     *  - Contract 5: the shell records its own write to a UI-written field as acknowledged by a read
     *    that happens after it; this read does, because the shell notifies after the write.
     *  - The views are Compose state, so they are written from the main thread only. Published from the
     *    shell's thread, a collector can be resumed inline there (the Compose test clock does), and the
     *    composition's disposals then run off the main thread and throw, which left the screen frozen and
     *    the activity's own back handler taking the next back press.
     *
     * Known limitation, deliberately not solved: a keystroke typed in the same instant as a shell write
     * to the same field can win over it (the shell then reports it as an unseen shell write and the
     * model keeps the typed text); the window is one frame.
     */
    override fun changed(sections: List<ViewSection>) {
        val snap = read(sections.toSet()) ?: return
        post { publish(snap) }
    }

    /**
     * Read [s] and everything before it into one numbered snapshot, on whichever thread calls. Contract 5,
     * "Input sequence": the count of processed inputs is read FIRST, then the sections. A publish in between
     * only makes a view newer than its count (the safe direction). Each section keeps the count it was
     * read under: a field adopts a snapshot only when that count has reached the number of its own latest input.
     */
    private fun read(s: Set<ViewSection>): Snapshot? = synchronized(readLock) {
        val app = _app ?: return null
        val failed = ViewSection.FAILED in s || (isReal && !app.isAlive())
        val applied = app.inputsApplied().toLong()
        val cur = lastRead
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
            settings = pick(ViewSection.SETTINGS, cur?.settings) { app.settings() },
            compose = pick(ViewSection.COMPOSE, cur?.compose) { app.compose() },
            change = pick(ViewSection.CHANGE, cur?.change) { app.change() },
            payFrom = pick(ViewSection.PAY_FROM, cur?.payFrom) { app.payFrom() },
            confirm = pick(ViewSection.CONFIRM, cur?.confirm) { app.confirm() },
            coins = pick(ViewSection.COINS, cur?.coins) { app.coins() },
            sweep = pick(ViewSection.SWEEP, cur?.sweep) { app.sweep() },
            exportPsbt = pick(ViewSection.EXPORT_PSBT, cur?.exportPsbt) { app.exportPsbt() },
            fundingWalletScreen = pick(ViewSection.FUNDING_WALLET_SCREEN, cur?.fundingWalletScreen) { app.fundingWalletScreen() },
            privateKeys = pick(ViewSection.PRIVATE_KEYS, cur?.privateKeys) { app.privateKeys() },
            quantumKeys = pick(ViewSection.QUANTUM_KEYS, cur?.quantumKeys) { app.quantumKeys() },
            nbkList = pick(ViewSection.NBK_LIST, cur?.nbkList) { app.nbkList() },
            nbk = pick(ViewSection.NBK, cur?.nbk) { app.nbk() },
            nbkAddBitcoin = pick(ViewSection.NBK_ADD_BITCOIN, cur?.nbkAddBitcoin) { app.nbkAddBitcoin() },
            nbkWrite = pick(ViewSection.NBK_WRITE, cur?.nbkWrite) { app.nbkWrite() },
            nbkReview = pick(ViewSection.NBK_REVIEW, cur?.nbkReview) { app.nbkReview() },
            nbkSent = pick(ViewSection.NBK_SENT, cur?.nbkSent) { app.nbkSent() },
            nbkFaster = pick(ViewSection.NBK_FASTER, cur?.nbkFaster) { app.nbkFaster() },
            nbkContacts = pick(ViewSection.NBK_CONTACTS, cur?.nbkContacts) { app.nbkContacts() },
            nbkOwnCard = pick(ViewSection.NBK_OWN_CARD, cur?.nbkOwnCard) { app.nbkOwnCard() },
            nbkRecordCard = pick(ViewSection.NBK_RECORD_CARD, cur?.nbkRecordCard) { app.nbkRecordCard() },
            nbkCardSettings = pick(ViewSection.NBK_CARD_SETTINGS, cur?.nbkCardSettings) { app.nbkCardSettings() },
            nbkStepReview = pick(ViewSection.NBK_STEP_REVIEW, cur?.nbkStepReview) { app.nbkStepReview() },
            nbkAddContact = pick(ViewSection.NBK_ADD_CONTACT, cur?.nbkAddContact) { app.nbkAddContact() },
            nbkContact = pick(ViewSection.NBK_CONTACT, cur?.nbkContact) { app.nbkContact() },
            nbkCompare = pick(ViewSection.NBK_COMPARE, cur?.nbkCompare) { app.nbkCompare() },
            nbkNotePage = pick(ViewSection.NBK_NOTE_PAGE, cur?.nbkNotePage) { app.nbkNotePage() },
            nbkReceivedSats = pick(ViewSection.NBK_RECEIVED_SATS, cur?.nbkReceivedSats) { app.nbkReceivedSats() },
            nbkClose = pick(ViewSection.NBK_CLOSE, cur?.nbkClose) { app.nbkClose() },
            nbkBitcoin = pick(ViewSection.NBK_BITCOIN, cur?.nbkBitcoin) { app.nbkBitcoin() },
            applied = appliedBySection,
        )
        lastRead = fresh
        Snapshot(epoch, ++readSeq, fresh, applied, failed, s)
    }

    /** Main thread: publish a snapshot unless a newer one (or a newer app) has been published already. */
    private fun publish(snap: Snapshot?) {
        if (snap == null || snap.epoch != epoch) return
        if (snap.seq <= publishedSeq) {
            // Superseded by a newer snapshot already published: its sections still count as changed in the next
            // one, so a guard watching them cannot miss its release.
            droppedSections += snap.sections
            return
        }
        publishedSeq = snap.seq
        if (snap.failed) _failure.value = "Graffito stopped unexpectedly."
        // An input is dropped only by a snapshot that re-read ITS section after the shell applied it: the shell
        // does not echo an accepted input, and the base of a partial read ([lastRead]) never contains the
        // user's own text, so a snapshot of another section must not drop it (the field would fall back to its
        // pre-edit value, and a rebuilt field after rotation would show it). Keeping it is safe: the shell
        // rewriting that field notifies its section, and that re-read drops the input, so the shell wins.
        pendingInputs.values.removeAll { (n, input) ->
            val section = sectionOf(input)
            n <= (if (section == null) snap.applied else snap.views.applied[section] ?: 0L)
        }
        // A field's own latest input the shell has not processed yet outranks a snapshot read before
        // it (the same rule as the screen's field): keep the model's copy of it.
        val prev = _views.value?.changes ?: emptyMap()
        val changes = prev + (snap.sections + droppedSections).associateWith { (prev[it] ?: 0L) + 1 }
        droppedSections.clear()
        _views.value = pendingInputs.values.fold(snap.views.copy(changes = changes)) { v, p -> v.withInput(p.second) }
            .also { v -> if (routeTrace.lastOrNull() != v.ui.screen) routeTrace.add(v.ui.screen) }
    }

    /** The section whose view holds the field [input] writes (null: an input this model keeps no copy of). */
    private fun sectionOf(input: ViewInput): ViewSection? = when (input) {
        is ViewInput.AdvancedExpanded, is ViewInput.EntropySalt -> ViewSection.BACKUP_WORDS
        is ViewInput.QuizAnswer -> ViewSection.QUIZ
        is ViewInput.ImportText -> ViewSection.IMPORT_KEY
        is ViewInput.NbCreateName -> ViewSection.ACCOUNT_PICKER
        is ViewInput.ShowArchived -> ViewSection.NOTEBOOKS
        is ViewInput.FilterExpanded -> ViewSection.HOME
        is ViewInput.NoteUnlockPassphrase -> ViewSection.NOTE
        is ViewInput.NbRenameInput, is ViewInput.BumpRate, is ViewInput.RenameInput, is ViewInput.RenamePqInput -> ViewSection.MODALS
        is ViewInput.NodeCoreUser, is ViewInput.NodeCorePass, is ViewInput.NodeCoreSaveCreds, is ViewInput.NodeCustomText,
        is ViewInput.ExplorerIndex, is ViewInput.ExplorerCustomText, is ViewInput.ChunkText, is ViewInput.ChunkCustom,
        is ViewInput.LocktimeMode, is ViewInput.LocktimeText, is ViewInput.ComposeDefaultVisibility, is ViewInput.ComposeDefaultFeeTier,
        is ViewInput.ComposeDefaultFeeRate, is ViewInput.ComposeDefaultGift, is ViewInput.ComposeDefaultPayfrom,
        is ViewInput.ComposeDefaultCoins, is ViewInput.ComposeDefaultPqMlkem -> ViewSection.SETTINGS
        is ViewInput.ComposeText, is ViewInput.RateText, is ViewInput.GiftSats, is ViewInput.PqPassphraseText, is ViewInput.SheetKind,
        is ViewInput.CardOpen, is ViewInput.PromoteDefault -> ViewSection.COMPOSE
        is ViewInput.ChangeAddress -> ViewSection.UI
        is ViewInput.SweepRateText, is ViewInput.SweepInputsExpanded, is ViewInput.SweepFundExternal,
        is ViewInput.SweepLocktimeHeight, is ViewInput.SweepLocktimeExpanded -> ViewSection.SWEEP
        is ViewInput.FundingDescriptor -> ViewSection.FUNDING_WALLET_SCREEN
        is ViewInput.FundRenameInput -> ViewSection.MODALS
        is ViewInput.RevealShowSeedqr -> ViewSection.PRIVATE_KEYS
        is ViewInput.PqGenExtra, is ViewInput.PqImportText -> ViewSection.QUANTUM_KEYS
        else -> null
    }

    private fun post(block: () -> Unit) { main.post(block) }

    /** Run [block] on the main thread and wait for it (inline when already there). */
    private fun <T> onMain(block: () -> T): T {
        if (android.os.Looper.myLooper() == android.os.Looper.getMainLooper()) return block()
        val task = java.util.concurrent.FutureTask(block)
        main.post(task)
        return task.get()
    }

    /**
     * Re-read [section] now. A read acknowledges the shell's writes to that section's UI-written
     * fields (Contract 5): the shell clears the entropy salt when a create flow ends, without a
     * notification this model could rely on, and rejects the next `EntropySalt` input until the
     * section has been read.
     */
    fun reread(section: ViewSection) {
        if (_app == null) return
        val snap = read(setOf(section))
        onMain { publish(snap) }
    }

    /** The activity has stopped, not for a configuration change (main thread): [LeavingTheApp.enteredBackground]. */
    fun enteredBackground() = leaving.enteredBackground()

    /** The activity is starting (main thread), every time: [LeavingTheApp.enteredForeground]. */
    fun enteredForeground() = leaving.enteredForeground()

    /** Send a user action to the shell. Returns at once; dropped before the app is up. */
    fun dispatch(action: Action) { _app?.dispatch(action) }

    /** Send a UI-written view field (a text being typed, a toggle). Returns at once with the input's sequence number (0: nothing was queued). */
    fun input(input: ViewInput): Long = onMain {
        val app = _app ?: return@onMain 0L
        // The shell does not echo a UI write, so this model's own copy of the
        // field changes with it: a recreated composition (rotation, a theme
        // switch) then shows what the shell holds. Done on the main thread
        // like every publish, before the call, so a later shell rewrite always wins.
        _views.value = _views.value?.withInput(input)
        val n = app.setInput(input).toLong()
        if (n > 0) pendingInputs[input::class] = n to input
        n
    }

    /** Fixture mode only (test hooks): replace the state with a named fixture. Safe from any thread. */
    fun loadFixture(name: String) {
        check(testHooksEnabled()) { "fixtures need a test-hooks build" }
        onMain {
            app.loadFixture(name)
            pendingInputs.clear()
            val snap = read(ALL_VIEWS)
            publish(snap)
        }
    }

    /** After a failure: stop the dead app (it keeps the one-app slot until then) and start again. */
    fun restart() {
        if (!isReal || startJob?.isActive == true) return
        onMain {
            shutdown()
            _failure.value = null
            _ready.value = false
        }
        start()
    }

    private fun shutdown() = onMain {
        host.cancelPending()
        // One step under the read lock: a callback either read before it (its snapshot carries the old epoch
        // and is dropped on publish) or finds no app (and publishes nothing). The counters are not reset: the
        // epoch alone separates the old app's snapshots from the next one's, and a restarted app's reads
        // number on from the old ones, so publishedSeq never rejects them.
        val old = synchronized(readLock) {
            epoch++
            lastRead = null
            _app.also { _app = null }
        }
        pendingInputs.clear()
        droppedSections.clear()
        old?.let { runCatching { it.shutdown() }; runCatching { it.close() } }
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
