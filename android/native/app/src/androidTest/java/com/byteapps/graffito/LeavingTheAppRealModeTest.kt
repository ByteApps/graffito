package com.byteapps.graffito

import android.app.Activity
import android.content.res.Configuration
import android.hardware.display.DisplayManager
import android.os.SystemClock
import android.view.Display
import android.view.Surface
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.junit4.createEmptyComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.lifecycle.Lifecycle
import androidx.test.core.app.ActivityScenario
import androidx.test.platform.app.InstrumentationRegistry
import androidx.test.runner.lifecycle.ActivityLifecycleMonitorRegistry
import androidx.test.runner.lifecycle.Stage
import java.io.File
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.AppConfig
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_ffi.GraffitoException
import uniffi.graffito_shell.Route

/**
 * Leaving the app drops the decrypted key: the REAL shell, the real AndroidKeyStore and the real lifecycle (the Home
 * key, a rotation, the system's file picker; the return is a start from the shell, as the launcher does it).
 *
 * What the shell did is read from its `cb:` lines: `away seed=0` (the key is out of memory) or `away seed=1` (kept),
 * `unlock ask` (a tap needed the key and asked for it) and `unlock ok`. A test that expects no such line first makes a
 * tap that needs the key go through, so an absent line is an answer and not a line that is still to come.
 *
 * Same guards as the other real-mode tests ([RealEnv]); public BIP-39 vectors or keys made for the run. The
 * authentication answer is the host's test stub: the real prompt needs a person.
 */
class LeavingTheAppRealModeTest {
    @get:Rule(order = 0) val noErrorDialogs = TestEnv.HideErrorDialogs()
    @get:Rule(order = 1) val rule = createEmptyComposeRule()
    private val inst = InstrumentationRegistry.getInstrumentation()
    private var scenario: ActivityScenario<MainActivity>? = null
    private lateinit var model: AppViewModel
    private lateinit var activity: MainActivity
    private lateinit var dataDir: File
    private val extraDirs = mutableListOf<File>()
    private var savedRotation: Pair<String?, String?>? = null

    private val alias = "graffito.identity-key"

    @Before fun start() {
        RealEnv.requireNoKey()
        RealEnv.startCapture()
        dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
    }

    @After fun stop() {
        try {
            scenario?.close()
            // An activity started by comeBack() after its predecessor was finished may be unknown to the scenario.
            inst.runOnMainSync { liveActivities().forEach { it.finish() } }
            poll("every activity is gone") { var n = 0; inst.runOnMainSync { n = liveActivities().size }; n == 0 }
        } finally {
            RealEnv.endRun()
            (extraDirs + dataDir).forEach { RealEnv.deleteTree(it) }
            // Last: it can fail, and the key and the data must be gone by then.
            savedRotation?.let { (auto, user) -> TestEnv.applyRotation(auto, user) }
        }
    }

    // ---- the activity ------------------------------------------------------------------------------------------

    private fun liveActivities(): List<Activity> = Stage.values().filter { it != Stage.DESTROYED }
        .flatMap { ActivityLifecycleMonitorRegistry.getInstance().getActivitiesInStage(it) }
        .filterIsInstance<MainActivity>().distinct()

    /** Waits without the Compose rule, which has no hierarchy to look at while the activity is stopped. */
    private fun poll(what: String, ms: Long = WAIT_MS, ok: () -> Boolean) {
        val end = SystemClock.elapsedRealtime() + ms
        while (!ok()) {
            if (SystemClock.elapsedRealtime() > end) throw AssertionError("$what: not within $ms ms; cb=${RealEnv.cbLines().takeLast(8)}")
            Thread.sleep(20)
        }
    }

    private fun takeResumed(not: Activity? = null) {
        var a: MainActivity? = null
        poll("a resumed activity") {
            inst.runOnMainSync {
                a = ActivityLifecycleMonitorRegistry.getInstance().getActivitiesInStage(Stage.RESUMED)
                    .filterIsInstance<MainActivity>().firstOrNull { it !== not }
            }
            a != null
        }
        activity = a!!
        inst.runOnMainSync { model = activity.model }
    }

    private fun launch(ready: Boolean = true) {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir.absolutePath))  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
        takeResumed()
        if (ready) rule.waitUntil(WAIT_MS) { model.ready.value }
    }

    private fun lifecycle() = activity.lifecycle.currentState

    private fun awaitStopped(how: String) = poll("$how stops the activity") { lifecycle() == Lifecycle.State.CREATED }

    private fun home() {
        takeResumed() // a turned screen can have made another activity since the last look
        TestEnv.shell("input keyevent KEYCODE_HOME")
        awaitStopped("Home")
    }

    /** Home, and what the shell then says about the key: true when it is still in memory. */
    private fun leave(what: String): Boolean {
        val from = mark()
        home()
        return keptAfter(from, what)
    }

    private fun keptAfter(from: Int, what: String): Boolean {
        poll("the away line, $what") { since(from).any { it.startsWith("away seed=") } }
        TestEnv.record("$what: ${since(from).first { it.startsWith("away seed=") }}, onStop held the main thread for ${model.leaving.lastMs} ms")
        return since(from).first { it.startsWith("away seed=") } == "away seed=1"
    }

    /**
     * Back to the task, from the shell. The extras are for a start that has to make a new activity: without them it
     * would open the app's own data directory. An activity that is still there ignores them.
     */
    private fun comeBack() {
        startFromTheShell()
        takeResumed()
    }

    private fun startFromTheShell() {
        val pkg = inst.targetContext.packageName
        check(pkg != "com.byteapps.graffito") { "these tests run in the dev app only" }
        TestEnv.shell(
            "am start -n $pkg/${MainActivity::class.java.name} --es $EXTRA_DATA_DIR ${dataDir.absolutePath} " +
                "--es $EXTRA_NETWORK regtest --ez $EXTRA_AUTH true --ez $EXTRA_CAN_ASK_TO_UNLOCK false",
        )
    }

    // ---- the shell's lines -------------------------------------------------------------------------------------

    private fun mark() = RealEnv.cbLines().size
    private fun since(from: Int) = RealEnv.cbLines().drop(from)
    private fun asked(from: Int) = since(from).count { it == "unlock ask" }
    private fun unlocked(from: Int) = since(from).count { it == "unlock ok" }

    // ---- the screens -------------------------------------------------------------------------------------------

    private fun count(tag: String) = rule.onAllNodesWithTag(tag, useUnmergedTree = true).fetchSemanticsNodes().size

    private fun waitRoute(r: Route) {
        // Just after a return there may be no resumed Compose hierarchy yet, which throws.
        rule.waitUntil(WAIT_MS) { model.views.value?.ui?.screen == r && runCatching { count(Ids.screen(r)) }.getOrDefault(0) == 1 }
        rule.waitForIdle()
    }

    private fun tap(tag: String) { rule.onNodeWithTag(tag).settledClick(rule) }

    private fun fieldText(tag: String): String =
        rule.onNodeWithTag(tag).fetchSemanticsNode().config.getOrNull(SemanticsProperties.EditableText)?.text ?: ""

    private fun typeImport() {
        waitRoute(Route.ONBOARDING)
        tap(Ids.DOOR_IMPORT)
        waitRoute(Route.IMPORT_KEY)
        rule.onNodeWithTag(Ids.IMPORT_FIELD).performTextReplacement(RealEnv.ABANDON)
        rule.waitUntil(WAIT_MS) { model.app.importKey().importReady }
    }

    private fun confirmImport() {
        rule.waitUntil(WAIT_MS) { !rule.onNodeWithTag(Ids.IMPORT_CONFIRM).fetchSemanticsNode().config.contains(SemanticsProperties.Disabled) }
        tap(Ids.IMPORT_CONFIRM)
        rule.useItAnyway()
        waitRoute(Route.NOTEBOOKS)
        assertTrue("the import saved the key", RealEnv.blob.exists())
    }

    private fun launchWithSavedKey() {
        launch()
        typeImport()
        confirmImport()
    }

    /** From the notebook list: a tap that needs the key. */
    private fun openNotebook() {
        waitRoute(Route.NOTEBOOKS)
        tap(Ids.notebookRow(0))
        waitRoute(Route.HOME)
    }

    private fun openNotebookAskingOnce(what: String) {
        val from = mark()
        openNotebook()
        assertEquals("$what: one question, one answer, ${since(from)}", 1 to 1, asked(from) to unlocked(from))
    }

    private fun openNotebookWithoutAsking(what: String) {
        val from = mark()
        openNotebook()
        assertEquals("$what: the key was still in memory, ${since(from)}", 0, asked(from))
    }

    /**
     * The system back, from a notebook to the list. It is pressed on the activity that is resumed now, once its screen
     * handles back: [activity] may have been replaced since the last look (a return on a turned screen makes two), and
     * back on a replaced one finds no handler and closes the task. Look and press are one step on the main thread.
     */
    private fun back() {
        poll("a resumed activity that handles back") {
            var pressed = false
            inst.runOnMainSync {
                val now = ActivityLifecycleMonitorRegistry.getInstance().getActivitiesInStage(Stage.RESUMED)
                    .filterIsInstance<MainActivity>().firstOrNull { it.onBackPressedDispatcher.hasEnabledCallbacks() }
                if (now != null) {
                    activity = now
                    model = now.model
                    now.onBackPressedDispatcher.onBackPressed()
                    pressed = true
                }
            }
            pressed
        }
    }

    private fun openSettings() {
        tap(Ids.TAB_SETTINGS)
        waitRoute(Route.SETTINGS)
    }

    // ---- tests -------------------------------------------------------------------------------------------------

    @Test fun homeDropsTheKeyAndTheNextTapThatNeedsItAsksOnceAndGoesOn() {
        launchWithSavedKey()
        // What one read of the saved key costs here, next to what onStop waited (recorded by leave()).
        val blob = RealEnv.blob.readBytes()
        val reads = List(5) {
            val t0 = System.nanoTime()
            Ks.open(alias, blob).fill(0)
            (System.nanoTime() - t0) / 1_000_000.0
        }
        TestEnv.record("one key store decrypt, level=${Ks.level(alias)}, ms: ${reads.joinToString { "%.1f".format(java.util.Locale.US, it) }}")
        for (round in 1..2) {
            val before = model
            assertFalse("round $round: the key is dropped", leave("home, round $round"))
            val from = mark()
            comeBack()
            assertSame("the same session", before, model)
            waitRoute(Route.NOTEBOOKS)
            assertEquals("the return itself asks nothing", 0, asked(from))
            openNotebookAskingOnce("round $round")
            back()
            waitRoute(Route.NOTEBOOKS)
        }
    }

    // ---- a phone that is really locked, with a throwaway PIN (PhoneLock: an emulator only) -------------------------

    /** Power button, unlock, the next tap. The key is out of memory while the phone is locked. */
    private fun lockAndUnlock(what: String) {
        val from = mark()
        PhoneLock.lock()
        awaitStopped("the lock")
        assertFalse("$what: the key is dropped", keptAfter(from, what))
        PhoneLock.unlock()
        takeResumed()
        openNotebook()
        val lines = since(from)
        assertTrue("$what: nothing is lost: $lines", lines.none { it.contains("key-lost") || it.startsWith("keystore create") })
        assertEquals("$what: read again, once, $lines", 1, unlocked(from))
        back()
        waitRoute(Route.NOTEBOOKS)
    }

    /**
     * Two rounds or more: a key was seen to open still when isDeviceLocked was true already, so a check now and then may
     * not be refused. From API 36 one round at least must have been refused, or this has not tested that case.
     */
    private fun refusedAtLeastOnce(what: String, round: (Int) -> Unit) {
        var refused = 0
        var n = 0
        while (n < 2 || (refused == 0 && n < 5 && android.os.Build.VERSION.SDK_INT >= 36)) {
            val from = mark()
            round(n++)
            if ("keystore locked account=$what" in since(from)) refused++
        }
        TestEnv.record("$what: $refused of $n rounds were refused by the lock")
        assertEquals("refused from API 36", android.os.Build.VERSION.SDK_INT >= 36, refused > 0)
    }

    /** A key that an earlier build made opens while locked too, so the check at the stop can drop the seed. */
    @Test fun lockingThePhoneDropsTheSeedOfAnOlderKeyAndTheWalletGoesOn() = PhoneLock.withPin {
        Ks.makeOldStyleKey(alias)
        launchWithSavedKey()
        repeat(2) { lockAndUnlock("power button, older key, round $it") }
    }

    /**
     * From API 36 the saved key needs the phone unlocked, and the power button locks it before the activity stops. The
     * check that the saved key still opens is then refused. The seed goes all the same: round 0 on the proof of the
     * store, round 1 on that of the read after it.
     */
    @Test fun lockingThePhoneDropsTheSeedOfANewKeyAndTheWalletGoesOn() = PhoneLock.withPin {
        launchWithSavedKey()
        refusedAtLeastOnce("seed") { lockAndUnlock("power button, new key, round $it") }
        assertFalse("Home, unlocked, drops it", leave("home after the power button"))
    }

    /** The saved key's own key went away meanwhile: on a locked phone too, what is in memory is the last copy. */
    @Test fun lockingThePhoneKeepsTheSeedWhoseSavedKeyIsLost() = PhoneLock.withPin {
        launchWithSavedKey()
        Ks.store().deleteEntry(alias)
        val from = mark()
        PhoneLock.lock()
        awaitStopped("the lock")
        assertTrue("the last copy is kept", keptAfter(from, "power button, saved key lost"))
        assertFalse("the check makes no new key", Ks.store().containsAlias(alias))
        PhoneLock.unlock()
        takeResumed()
        openNotebookWithoutAsking("after the unlock")
    }

    /** The quantum key goes with the seed, and the next export reads the same one again. */
    @Test fun lockingThePhoneDropsTheQuantumKeyToo() = PhoneLock.withPin {
        launchWithSavedKey()
        openSettings()
        openQuantumKeys()
        tap(Ids.PQ_GENERATE)
        rule.waitUntil(30_000) { model.app.ui().pqImportFp.isNotEmpty() && count(Ids.PQ_OPEN_EXPORT) == 1 }
        val armor = exportQuantumKey()
        refusedAtLeastOnce("quantum") { round ->
            val from = mark()
            PhoneLock.lock()
            awaitStopped("the lock")
            assertFalse("round $round: the seed is dropped", keptAfter(from, "power button with a quantum key, round $round"))
            poll("round $round: the quantum key is dropped") { "away quantum-key dropped" in since(from) }
            PhoneLock.unlock()
            takeResumed()
            waitRoute(Route.QUANTUM_KEYS)
            assertTrue("round $round: the same quantum key", armor == exportQuantumKey())
        }
    }

    /** Behind the lock screen the saved key does not open yet. The return opens the wallet by itself, with no restart. */
    @Test fun aStartOnALockedPhoneOpensTheWalletAfterTheUnlock() = PhoneLock.withPin {
        launchWithSavedKey()
        leave("home, before the start while locked")
        PhoneLock.lock()
        inst.runOnMainSync { liveActivities().forEach { it.finish() } }
        poll("the first activity is gone") { var n = 1; inst.runOnMainSync { n = liveActivities().size }; n == 0 }
        val from = mark()
        startFromTheShell()
        poll("the boot read is over") { since(from).any { it == "boot unlock put off (away)" || it.startsWith("unlock ") } }
        val lines = since(from)
        TestEnv.record("start while locked: $lines")
        assertEquals("the key needs the phone unlocked from API 36", android.os.Build.VERSION.SDK_INT >= 36, "keystore locked account=seed" in lines)
        assertTrue("nothing is lost: $lines", lines.none { it.contains("key-lost") })
        PhoneLock.unlock()
        takeResumed()
        openNotebook()
        assertTrue("the return read the key by itself: ${since(from)}", "boot unlock again" in since(from))
    }

    /** The key store's key goes away while the app is open: the key in memory is the last copy and stays. */
    @Test fun aSavedKeyThatNoLongerOpensIsKeptInMemory() {
        launchWithSavedKey()
        Ks.store().deleteEntry(alias)
        assertFalse(Ks.store().containsAlias(alias))
        val blob = RealEnv.blob.readBytes()
        assertTrue("the last copy is kept", leave("home, saved key lost"))
        assertFalse("the check makes no new key", Ks.store().containsAlias(alias))
        assertArrayEquals("and leaves the file alone", blob, RealEnv.blob.readBytes())
        comeBack()
        openNotebookWithoutAsking("after the return")
    }

    @Test fun aRotationDropsNothingAndTheNewActivityStillReportsLeaving() {
        launchWithSavedKey()
        val (oldActivity, oldModel) = activity to model
        val from = mark()
        val was = activity.resources.configuration.orientation
        rotateAwayFrom(was)
        takeResumed(not = oldActivity)
        assertNotSame("the rotation made a new activity", oldActivity, activity)
        assertTrue("and turned it", activity.resources.configuration.orientation != was)
        assertSame("on the same session", oldModel, model)
        openNotebookWithoutAsking("after the rotation")
        assertEquals("the shell was not told of any leaving", emptyList<String>(), since(from).filter { it.startsWith("away ") })

        assertFalse("Home after the rotation drops the key", leave("home after a rotation"))
        comeBack()
        // Home itself turns the screen back, so the return may turn it once more and make another activity.
        poll("the return is turned") { takeResumed(); activity.resources.configuration.orientation != was }
        waitRoute(Route.HOME)
        back()
        openNotebookAskingOnce("after Home")
    }

    /** Turned while stopped, so the return makes a new activity on the same session: one leaving, one return. */
    @Test fun aRotationWhileStoppedKeepsTheSessionAndTheReturnCounts() {
        launchWithSavedKey()
        val (oldActivity, oldModel) = activity to model
        val was = activity.resources.configuration.orientation
        assertFalse("the key is dropped", leave("home before a rotation"))
        var from = mark()
        homeSettles()
        rotateAwayFrom(was)
        comeBack()
        for (again in 1..2) {
            if (returnTurned(oldActivity, was)) break
            TestEnv.record("the emulator's display did not turn with the return, once more")
            assertEquals("no second leaving was reported", emptyList<String>(), since(from).filter { it.startsWith("away ") })
            leave("home, the display had not turned")
            homeSettles()
            turnAfresh(was)
            from = mark()
            comeBack()
        }
        poll("the return turned it, display at ${displayRotation()}") {
            takeResumed(not = oldActivity)
            activity.resources.configuration.orientation != was
        }
        assertSame("on the same session", oldModel, model)
        openNotebookAskingOnce("after the rotation while stopped")
        assertEquals("no second leaving was reported", emptyList<String>(), since(from).filter { it.startsWith("away ") })
        assertFalse("and the next Home drops the key again", leave("home after a rotation while stopped"))
    }

    private fun displayRotation(): Int =
        inst.targetContext.getSystemService(DisplayManager::class.java).getDisplay(Display.DEFAULT_DISPLAY).rotation

    /**
     * False when the display itself is upright again some seconds after the return, with the turned rotation set: the
     * emulator's miss, not the app's (CI, #250: a turned activity, then an upright one 0.6 s later, then nothing for
     * 20 s). The first activity after the return can still have the home screen's side up; the turned one replaces it.
     */
    private fun returnTurned(old: Activity, was: Int): Boolean {
        val upright = if (was == Configuration.ORIENTATION_PORTRAIT) Surface.ROTATION_0 else Surface.ROTATION_90
        val end = SystemClock.elapsedRealtime() + 6_000
        while (SystemClock.elapsedRealtime() < end) {
            takeResumed()
            if (activity !== old && activity.resources.configuration.orientation != was) return true
            Thread.sleep(50)
        }
        return displayRotation() != upright
    }

    /**
     * The animation to the home screen has ended. A return in the middle of it makes the emulator begin the turn, drop it
     * and leave the display upright for good (CI, #253: three returns, each about half a second after Home).
     */
    private fun homeSettles() {
        try {
            inst.uiAutomation.waitForIdle(1_000, 10_000)
        } catch (e: java.util.concurrent.TimeoutException) {
            TestEnv.record("the home screen was not quiet within 10 s")
        }
    }

    private fun rotateAwayFrom(orientation: Int) {
        savedRotation = TestEnv.getSetting("system", "accelerometer_rotation") to TestEnv.getSetting("system", "user_rotation")
        TestEnv.applyRotation("0", turnedFrom(orientation))
    }

    /** The rotation set back and then away again: a dropped turn is not tried again for a setting that stays the same. */
    private fun turnAfresh(orientation: Int) {
        TestEnv.applyRotation("0", if (turnedFrom(orientation) == "1") "0" else "1")
        TestEnv.applyRotation("0", turnedFrom(orientation))
    }

    private fun turnedFrom(orientation: Int) = if (orientation == Configuration.ORIENTATION_PORTRAIT) "1" else "0"

    @Test fun openPrivateKeysAreClosedOnReturn() {
        launchWithSavedKey()
        openSettings()
        tap(Ids.REVEAL_PRIVATE)
        waitRoute(Route.PRIVATE_KEYS)
        tap(Ids.privateKeyFormat("recovery"))
        rule.waitUntil(WAIT_MS) { count(Ids.PRIVATE_KEY_VALUE) == 1 && model.app.privateKeys().revealWordList.size > 0 }
        assertFalse("the key is dropped", leave("home from Private keys"))
        poll("the shell closes the screen while away") { model.app.route() == Route.SETTINGS }
        assertEquals("the words are wiped", 0, model.app.privateKeys().revealWordList.size)
        assertTrue("and the value", model.app.privateKeys().revealPrivateValue.isEmpty())
        comeBack()
        waitRoute(Route.SETTINGS)
        assertEquals("nothing of it is on the screen", 0, count(Ids.PRIVATE_KEY_VALUE))
    }

    /** Words already written down must be the ones the quiz asks for, and what was typed there stays too. */
    @Test fun aNewPhraseAndTheTypedQuizSurvive() {
        launch()
        waitRoute(Route.ONBOARDING)
        tap(Ids.DOOR_CREATE_DEVICE)
        waitRoute(Route.BACKUP_WORDS)
        val words = model.app.ui().backupWordList.reveal()
        leave("home from the backup words")
        comeBack()
        waitRoute(Route.BACKUP_WORDS)
        // No assertEquals on words: its message would print them.
        assertTrue("the same words are shown", words == model.app.ui().backupWordList.reveal())
        tap(Ids.BACKUP_CONTINUE)
        waitRoute(Route.QUIZ)
        val positions = model.app.quiz().quizPositions
        positions.forEachIndexed { i, p -> rule.onNodeWithTag(Ids.quizWordField(i + 1)).performTextInput(words[p - 1]) }
        rule.waitForIdle()
        leave("home from the quiz")
        comeBack()
        waitRoute(Route.QUIZ)
        assertTrue("the same questions", positions == model.app.quiz().quizPositions)
        positions.forEachIndexed { i, p -> assertTrue("answer ${i + 1} is still there", fieldText(Ids.quizWordField(i + 1)) == words[p - 1]) }
        tap(Ids.QUIZ_SUBMIT)
        waitRoute(Route.NOTEBOOKS)
        assertTrue("the phrase that was shown is the one saved", words.joinToString(" ") == String(Ks.open(alias, RealEnv.blob.readBytes())))
    }

    @Test fun aTypedImportAndADraftSurvive() {
        launch()
        typeImport()
        leave("home from Import")
        comeBack()
        waitRoute(Route.IMPORT_KEY)
        assertTrue("the typed phrase is still there", fieldText(Ids.IMPORT_FIELD) == RealEnv.ABANDON)
        confirmImport()

        openNotebook()
        tap(Ids.COMPOSE_OPEN)
        waitRoute(Route.CONTACTS)
        rule.onAllNodesWithTag(Ids.PICK_CONTACT)[0].settledClick(rule)  // the first row is myself
        waitRoute(Route.COMPOSE)
        val draft = "a draft from before"
        rule.onNodeWithTag(Ids.COMPOSE_TEXT).performTextInput(draft)
        rule.waitUntil(WAIT_MS) { model.views.value?.compose?.composeText == draft }
        assertFalse("the key is dropped behind a draft", leave("home from Compose"))
        val from = mark()
        comeBack()
        waitRoute(Route.COMPOSE)
        assertEquals("the draft is on the screen", draft, fieldText(Ids.COMPOSE_TEXT))
        assertEquals("and in the shell", draft, model.app.compose().composeText)
        assertEquals("nothing was asked for it", 0, asked(from))
    }

    @Test fun theQuantumKeyIsDroppedAndReadAgainAndItsExportIsClosed() {
        launchWithSavedKey()
        openSettings()
        openQuantumKeys()
        tap(Ids.PQ_GENERATE)
        rule.waitUntil(30_000) { model.app.ui().pqImportFp.isNotEmpty() && count(Ids.PQ_OPEN_EXPORT) == 1 }
        val armor = exportQuantumKey()

        val left = mark()
        assertFalse("the seed is dropped", leave("home from the quantum key export"))
        poll("the quantum key is dropped") { since(left).contains("away quantum-key dropped") }
        poll("its export is closed and wiped") { model.app.modals().pqImportedPrivateValue.isEmpty() }
        comeBack()
        waitRoute(Route.QUANTUM_KEYS) // the screen stays, without the export
        assertEquals(0, count(Ids.PQ_EXPORTED_QR))

        // Not in memory any more, so the next export reads it from the key store, and it is the same key.
        val from = mark()
        val again = exportQuantumKey()
        rule.waitUntil(WAIT_MS) { since(from).any { it.startsWith("keystore level=") && it.endsWith("account=quantum") } }
        assertTrue("the same quantum key", armor == again)
    }

    /** From Settings. */
    private fun openQuantumKeys() {
        tap(Ids.OPEN_PQ_KEYS)
        waitRoute(Route.QUANTUM_KEYS)
        if (count(Ids.PQ_GENERATE) == 0) tap(Ids.PQ_ADVANCED_TOGGLE)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_GENERATE) == 1 }
    }

    /** Leaves the export open. */
    private fun exportQuantumKey(): String {
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_OPEN_EXPORT) == 1 }
        tap(Ids.PQ_OPEN_EXPORT)
        rule.waitUntil(WAIT_MS) { count(Ids.MODAL_PQ_EXPORT) == 1 }
        tap(Ids.PQ_EXPORT_REVEAL)
        rule.waitUntil(WAIT_MS) { count(Ids.PQ_EXPORTED_QR) == 1 }
        return model.app.modals().pqImportedPrivateValue.reveal().also { assertTrue("a key was revealed", it.contains("-----BEGIN ")) }
    }

    /** The system's picker stops the activity while the shell thread waits for its answer. */
    @Test fun aFilePickerDropsTheKeyAndClosingItLeavesAWorkingApp() {
        launchWithSavedKey()
        openSettings()
        openQuantumKeys()
        val from = mark()
        tap(Ids.PQ_IMPORT_FILE)
        awaitStopped("the file picker")
        assertFalse("dropped although the shell thread waits", keptAfter(from, "file picker"))
        // Back closes the picker; more than one press when it opened inside a folder. Never pressed into our own window.
        var presses = 0
        while (lifecycle() == Lifecycle.State.CREATED && presses++ < 6) {
            TestEnv.shell("input keyevent KEYCODE_BACK")
            val end = SystemClock.elapsedRealtime() + 3_000
            while (lifecycle() == Lifecycle.State.CREATED && SystemClock.elapsedRealtime() < end) Thread.sleep(20)
        }
        TestEnv.touchMode()
        takeResumed()
        waitRoute(Route.QUANTUM_KEYS)
        tap(Ids.NAV_BACK)
        waitRoute(Route.SETTINGS)
        tap(Ids.TAB_NOTES)
        openNotebookAskingOnce("after the picker")
    }

    /**
     * The system takes the stopped activity down to free memory, and its session with it; the next one starts as not
     * away. releaseInstance() asks the system for just that: the activity is destroyed but not finished, and the
     * return makes it again.
     */
    @Test fun anActivityTheSystemDestroyedStartsAFreshSession() {
        launchWithSavedKey()
        assertFalse(leave("home, before the activity is destroyed"))
        val (oldActivity, oldModel) = activity to model
        // False until the system has heard of the stop and holds the saved state.
        poll("the system lets go of the activity") { var ok = false; inst.runOnMainSync { ok = oldActivity.releaseInstance() }; ok }
        poll("the activity is destroyed") { lifecycle() == Lifecycle.State.DESTROYED }
        assertFalse("destroyed, not finished", oldActivity.isFinishing)
        val from = mark()
        comeBack()
        assertNotSame(oldModel, model)
        rule.waitUntil(WAIT_MS) { model.ready.value }
        waitRoute(Route.NOTEBOOKS) // the unlock at start is not refused
        openNotebookWithoutAsking("after the start")
        assertEquals("no leaving was reported", emptyList<String>(), since(from).filter { it.startsWith("away ") })
        assertFalse("and the new session drops its key", leave("home from the new activity"))
    }

    /**
     * The user leaves while the app is still starting: a second session holds the one slot, so there is no app to tell
     * at that moment. It is told as soon as it exists, and the return brings it back.
     */
    @Test fun leavingBeforeTheAppIsReadyIsNotForgotten() {
        launchWithSavedKey()
        val closing = mark()
        scenario!!.close()
        scenario = null
        poll("the first session saw the leaving") { since(closing).any { it.startsWith("away seed=") } }

        val other = RealEnv.newDataDir().also { RealEnv.acceptTerms(it); extraDirs += it }
        val holder = holdTheSlot(other)
        val from: Int
        try {
            launch(ready = false)
            from = mark()
            home()
            assertFalse("the app is still waiting for the slot", model.ready.value)
            assertTrue("nobody was told yet: ${since(from)}", since(from).none { it.startsWith("away ") })
        } finally {
            holder.shutdown()
            holder.close()
        }
        poll("the app starts in the background") { model.ready.value }
        toldOnceWhileAway(from, "ready while away")
        returnToTheOpenWallet()
    }

    /** "Try again" on the failure screen, and then the user leaves: the app that replaces the first is told as well. */
    @Test fun anAppRestartedWhileAwayIsToldToo() {
        launchWithSavedKey()
        val before = model
        assertFalse("the key is dropped", leave("home, before the restart"))
        val old = model.app
        val from = mark()
        inst.runOnMainSync { model.restart() }
        poll("the new app is ready") { model.ready.value }
        assertNotSame("another app", old, model.app)
        toldOnceWhileAway(from, "restarted while away")
        returnToTheOpenWallet()
        assertSame("the same view model", before, model)
    }

    /**
     * An app that got ready while away hears of it, once, and its unlock at start is over. This line alone does not
     * show that no key came in later: [returnToTheOpenWallet] does.
     */
    private fun toldOnceWhileAway(from: Int, what: String) {
        assertFalse("$what: no key was kept", keptAfter(from, what))
        // Refused, or done just before the app was told. A read still waiting for the return would be used there.
        poll("$what: the unlock at start is over") { since(from).any { it == "key answer dropped (away)" || it.startsWith("unlock ") } }
        assertEquals("$what: told once, ${since(from)}", 1, since(from).count { it.startsWith("away seed=") })
    }

    /**
     * The return ends on the open wallet, not on Welcome: the shell tries the unlock at start again. The key has to be
     * read from the key store for it, or for the tap that follows, so none was in memory while away.
     */
    private fun returnToTheOpenWallet() {
        val from = mark()
        comeBack()
        openNotebook()
        poll("the key is read again after the return") { since(from).any { it.startsWith("keystore level=") && it.endsWith("account=seed") } }
    }

    private fun holdTheSlot(dir: File): GraffitoApp {
        var app: GraffitoApp? = null
        poll("the slot is free") {
            try {
                app = GraffitoApp.newReal(AppConfig(dir.absolutePath, "regtest", false), AndroidPlatformHost(inst.targetContext))
            } catch (e: GraffitoException.AlreadyRunning) { /* the first session is still ending */ }
            app != null
        }
        return app!!
    }
}
