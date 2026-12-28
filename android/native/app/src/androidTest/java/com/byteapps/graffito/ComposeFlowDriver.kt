package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onAllNodesWithText
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.filterToOne
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.compose.ui.test.performTextReplacement
import androidx.test.core.app.ActivityScenario
import java.io.File
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.OnboardingAction

/** Quantum-keys controls inside the screen's Advanced disclosure (closed until tapped). */
private val QUANTUM_ADVANCED = setOf(
    Ids.PQ_GENERATE, Ids.PQ_EXTRA_FIELD, Ids.PQ_IMPORT_FIELD, Ids.PQ_IMPORT_PASTE, Ids.PQ_IMPORT_FILE, Ids.PQ_IMPORT_SUBMIT,
    Ids.PQ_IMPORTED_COPY_PUBLIC,
)

/**
 * The flow runner's [AppDriver] over the REAL [MainActivity] with Compose UI
 * test: `load_fixture` hooks the activity's own view model, `wait_for` looks
 * for the tagged node, `screenshot` is the whole display. A step it cannot
 * do yet (typing, cb: log lines, controls of screens that are placeholders)
 * is reported unsupported, never faked.
 */
class ComposeFlowDriver(private val rule: ComposeTestRule) : AppDriver {
    private var scenario: ActivityScenario<MainActivity>? = null
    private var model: AppViewModel? = null
    val screenshots = mutableListOf<String>()

    // Real mode (fresh identity, no fixture): the real shell in a private data
    // dir on regtest. The app is launched lazily by the first step that needs
    // it, so a `hook accept_terms_config` can write the config first.
    private var real = false
    private var dataDir: File? = null
    private val builtScreens = setOf(
        "terms", "info", "onboarding", "entropy-source", "dice", "backup-words", "quiz", "import-key", "account-picker",
        "notebooks", "home", "note", "activity", "public-keys",
    )

    private fun unsupported(what: String): Nothing = throw DriverUnsupported("unsupported by the Compose driver: $what")

    private fun vm(): AppViewModel {
        model?.let { return it }
        throw DriverFailed("no activity launched")
    }

    override fun prepare(pre: FlowPreconditions) {
        val fixture = pre.fixture
        if (fixture == null) {
            if (!pre.freshIdentity) unsupported("preconditions other than a fixture or a fresh identity")
            if (pre.o.optBoolean("node")) unsupported("a funded node (no public network in these tests)")
            // The guard first: `real` (which makes close() wipe the key) is set only once it has passed.
            RealEnv.requireNoKey()
            real = true
            RealEnv.startCapture()
            dataDir = RealEnv.newDataDir()
            return
        }
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->  // bare-launch-ok: waits on model.ready, not a tag
            s.onActivity { model = it.model }
        }
    }

    private fun launchReal() {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s ->  // bare-launch-ok: real-mode data dir, a relaunch would not start from the same state
            s.onActivity { model = it.model }
        }
        rule.waitUntil(10_000) { model!!.ready.value }
    }

    /** The app, launched on first need in real mode. */
    private fun ensure() { if (real && scenario == null) launchReal() }

    fun close() {
        scenario?.close(); scenario = null; model = null
        if (real) { RealEnv.endRun(); dataDir?.let { RealEnv.deleteTree(it) } }
    }

    private fun idle() { rule.waitForIdle() }

    /** The node a `tap` means: ids that several controls share are told apart by their argument. */
    private fun target(id: String, args: Map<String, String>): androidx.compose.ui.test.SemanticsNodeInteraction {
        fun byText(t: String) = rule.onAllNodesWithTag(id).filterToOne(hasText(t, substring = true))
        return when (id) {
            // The direct create paths live under "More options": open the menu first when it is closed.
            "onboarding.create-12", "onboarding.create-18", "onboarding.own-randomness" -> {
                if (rule.onAllNodesWithTag(Ids.MORE_OPTIONS_MENU).fetchSemanticsNodes().isEmpty()) rule.onNodeWithTag(Ids.MORE_OPTIONS).performClick()
                rule.onNodeWithTag(id)
            }
            "entropy-source.pick-entropy-source" -> byText(if (args["source"] == "dice") "Dice rolls" else "This device")
            "account-picker.pick-account" -> rule.onNodeWithTag(Ids.accountRow(args["index"]?.toInt() ?: 0))
            "home.open-note" -> rule.onAllNodesWithTag(id)[args["index"]?.toInt() ?: 0]
            else -> rule.onNodeWithTag(id)
        }
    }

    override fun tap(id: String, args: Map<String, String>) {
        ensure()
        // Every Welcome action (all `onboarding.*` ids, and the entropy-source pick that follows a create)
        // waits for the shell's welcome-busy flag to clear (the boot check of the saved wallet answered, no
        // restore running): until then the shell refuses it, and a refused action is a flow that never
        // advances (RealModeFlowTest.f02 flaked on it after "Welcome busy").
        if (real && (id.startsWith("onboarding.") || id == "entropy-source.pick-entropy-source")) {
            try {
                rule.waitUntil(WAIT_MS) { !vm().app.onboarding().welcomeBusy }
            } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
                throw DriverFailed("Welcome still busy before tap $id (status: ${vm().app.ui().status})")
            }
        }
        if (id == "onboarding.door-create") {
            // The frozen spec's two-step create (`door-create`, then `pick-entropy-source`) is the Slint
            // shape; the native Welcome has no such control (every native create path is one action:
            // `door-create-device` / `-dice` / `-with-salt`, covered by OnboardingRealModeTest). The spec
            // is driven through the shell action it names; the entropy-source screen that follows is then
            // operated through its own UI. The welcome-busy wait above covers the boot check
            // (`welcome_busy` includes `boot_check_pending`, which is all `create_guard_pending` is).
            vm().dispatch(Action.Onboarding(OnboardingAction.DoorCreate(args["words"]?.toInt() ?: 24)))
            idle()
            return
        }
        // Private keys: the spec's one `private-select` with a format argument is one chip per format natively.
        if (id == "private-keys.private-select") return tap(Ids.privateKeyFormat(args["format"] ?: ""), emptyMap())
        // Quantum keys: Generate, the level cards and import sit in the Advanced disclosure; open it first.
        if (id in QUANTUM_ADVANCED && rule.onAllNodesWithTag(id).fetchSemanticsNodes().isEmpty() &&
            rule.onAllNodesWithTag(Ids.PQ_ADVANCED_TOGGLE).fetchSemanticsNodes().isNotEmpty()
        ) {
            rule.onNodeWithTag(Ids.PQ_ADVANCED_TOGGLE).performScrollTo().performClick()
            idle()
        }
        if (rule.onAllNodesWithTag(id).fetchSemanticsNodes().isEmpty()) {
            // A real app moves on its own thread: give the control a moment before calling it missing.
            if (real) try { rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(id).fetchSemanticsNodes().isNotEmpty() } } catch (e: Throwable) {}
            if (rule.onAllNodesWithTag(id).fetchSemanticsNodes().isEmpty()) unsupported("tap $id (no such control yet)")
        }
        if (real && id == "backup-words.backup-continue") try { textOf("backup-words.words") } catch (e: Exception) {}
        // A control that is disabled until the shell catches up (dice: "Create seed") is waited for.
        if (real) try {
            rule.waitUntil(WAIT_MS) {
                rule.onAllNodesWithTag(id).fetchSemanticsNodes().firstOrNull()
                    ?.config?.contains(androidx.compose.ui.semantics.SemanticsProperties.Disabled) == false
            }
        } catch (e: Exception) {}
        val n = target(id, args)
        try { n.performScrollTo() } catch (e: Throwable) { /* not in a scroll container */ }
        if (androidx.test.platform.app.InstrumentationRegistry.getArguments().getString("noSettle") != "1") settleBounds(id, n)
        tapDiag(id, n)
        n.performClick()
        idle()
        // A real import of the public phrase stops at the shell's question first; private keys do not.
        if (real && id == "import-key.import-confirm" && publishedPhraseTyped()) rule.useItAnyway(WAIT_MS)
    }

    private fun publishedPhraseTyped(): Boolean = vm().app.importKey().importText.reveal().trim() == RealEnv.ABANDON

    /**
     * `performClick` is a touch injection at the node's centre, and `waitForIdle` only covers Compose: the soft
     * keyboard that a focused field raises animates in its own window, and the pinned bar (Import, Continue) rides
     * up with it. A tap taken mid-animation lands on the old centre, hits the keyboard or empty space, and the shell
     * never sees the action (RealModeFlowTest.f02 flaked at its "import-confirm" tap: logcat showed the IME show
     * request ~0.1 s before the tap and ~1 s before `onShown`, and no `cb:` line followed). So wait, before the tap,
     * until the node's bounds have been identical for [STABLE_MS]; capped at [WAIT_MS], then tap anyway.
     */
    /** One log line per tap: what the touch is about to hit, and what the keyboard is doing (FlowTiming). */
    private fun tapDiag(id: String, n: androidx.compose.ui.test.SemanticsNodeInteraction) {
        try {
            val node = n.fetchSemanticsNode()
            val enabled = !node.config.contains(androidx.compose.ui.semantics.SemanticsProperties.Disabled)
            var ime = "?"
            scenario?.onActivity { a ->
                val ins = androidx.core.view.ViewCompat.getRootWindowInsets(a.window.decorView)
                ime = "visible=${ins?.isVisible(androidx.core.view.WindowInsetsCompat.Type.ime())} bottom=${ins?.getInsets(androidx.core.view.WindowInsetsCompat.Type.ime())?.bottom}"
            }
            if (id.startsWith("import-key.") || id.startsWith("onboarding.")) android.util.Log.i("FlowTiming", "tap $id enabled=$enabled bounds=${node.boundsInRoot} ime($ime)")
        } catch (e: Throwable) {}
    }

    private fun settleBounds(id: String, n: androidx.compose.ui.test.SemanticsNodeInteraction) {
        val t0 = System.currentTimeMillis()
        var last: androidx.compose.ui.geometry.Rect? = null
        var since = t0
        var moves = 0
        while (System.currentTimeMillis() - t0 < WAIT_MS) {
            val b = try { n.fetchSemanticsNode().boundsInRoot } catch (e: Throwable) { return }
            if (b != last) { if (last != null) moves++; last = b; since = System.currentTimeMillis() }
            else if (System.currentTimeMillis() - since >= STABLE_MS) break
            Thread.sleep(50)
            rule.waitForIdle()
        }
        val waited = System.currentTimeMillis() - t0
        if (moves > 0) android.util.Log.i("FlowTiming", "tap $id: bounds moved $moves times, settled after ${waited}ms")
    }

    /** The quiz answer is one word per field (Word 3, Word 7, Word 11): the spec's answer is spread over them. */
    private fun typeQuiz(text: String) {
        val words = text.trim().split(Regex("\\s+"))
        for (i in 1..3) {
            val n = rule.onNodeWithTag(Ids.quizWordField(i))
            try { n.performScrollTo() } catch (e: Throwable) {}
            // A short answer is sent as it is: a position the spec gave no word for stays empty.
            n.performTextReplacement(words.getOrElse(i - 1) { "" })
        }
        idle()
    }

    override fun typeText(id: String, text: String) {
        ensure()
        val n = if (id == "quiz.answer-field") rule.onNodeWithTag(Ids.QUIZ_WORD_1) else rule.onNodeWithTag(id)
        try { n.performScrollTo() } catch (e: Throwable) {}
        if (id == "quiz.answer-field") { typeQuiz(text); return }
        // A flow "type" sets the field's text (the spec retypes over a wrong answer), it does not append.
        n.performTextReplacement(text)
        idle()
        settleIme()
    }

    /**
     * Focusing a field asks for the soft keyboard, and that is asynchronous to Compose: the IME process starts its
     * input session (an `IC_GET_SURROUNDING_TEXT` round trip alone took 230 ms in the flaked run) and only then
     * animates the keyboard in, moving the pinned bar. The bounds of the next tap target can sit still through the
     * start-up gap and move afterwards, so [settleBounds] alone is not enough: wait here until the keyboard is up
     * and its inset has held still for [STABLE_MS]. Capped at 5 s (a device with no keyboard just proceeds).
     */
    private fun settleIme() {
        val t0 = System.currentTimeMillis()
        var last = -1
        var since = t0
        while (System.currentTimeMillis() - t0 < 5000) {
            var visible = false
            var bottom = 0
            scenario?.onActivity { a ->
                val ins = androidx.core.view.ViewCompat.getRootWindowInsets(a.window.decorView)
                visible = ins?.isVisible(androidx.core.view.WindowInsetsCompat.Type.ime()) == true
                bottom = ins?.getInsets(androidx.core.view.WindowInsetsCompat.Type.ime())?.bottom ?: 0
            }
            if (!visible || bottom != last) { last = if (visible) bottom else -1; since = System.currentTimeMillis() }
            else if (System.currentTimeMillis() - since >= STABLE_MS) break
            Thread.sleep(50)
        }
        android.util.Log.i("FlowTiming", "settleIme ${System.currentTimeMillis() - t0}ms inset=$last")
    }

    override fun key(name: String) {
        if (name == "back") TestEnv.systemBack() else unsupported("key $name")
    }

    override fun waitFor(id: String, timeoutMs: Long) {
        ensure()
        try {
            rule.waitUntil(timeoutMs) { rule.onAllNodesWithTag(id, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() }
        } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
            throw DriverFailed("$id is not shown")
        }
    }

    override fun textOf(id: String): String {
        ensure()
        // The quiz says which words are wrong next to the fields and hides the shell's raw line then (design review):
        // the spec's "a wrong answer surfaces a status message" is read from that per-field message.
        if (id == Ids.STATUS) {
            try { rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(id, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() || rule.onAllNodesWithText("doesn't match", substring = true, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() } } catch (e: Throwable) {}
            if (rule.onAllNodesWithTag(id, useUnmergedTree = true).fetchSemanticsNodes().isEmpty()) {
                val m = rule.onAllNodesWithText("doesn't match", substring = true, useUnmergedTree = true).fetchSemanticsNodes()
                if (m.isNotEmpty()) return m.first().config.getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""
            }
        }
        if (id == "backup-words.words" && rule.onAllNodesWithTag(id, useUnmergedTree = true).fetchSemanticsNodes().isEmpty()) lastText[id]?.let { return it }
        if (rule.onAllNodesWithTag(id, useUnmergedTree = true).fetchSemanticsNodes().isEmpty()) {
            try { rule.waitUntil(WAIT_MS) { rule.onAllNodesWithTag(id, useUnmergedTree = true).fetchSemanticsNodes().isNotEmpty() } } catch (e: Throwable) {}
            if (rule.onAllNodesWithTag(id, useUnmergedTree = true).fetchSemanticsNodes().isEmpty()) {
                // A control of a screen that is still a placeholder is not a failure of this build's screens.
                if (id.substringBefore('.') !in builtScreens && id.substringBefore('.') != "ui") unsupported("text of $id (screen not built yet)")
                throw DriverFailed("$id is not shown")
            }
        }
        val text = rule.onNodeWithTag(id, useUnmergedTree = true).fetchSemanticsNode().config
            .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""
        if (text.isNotEmpty()) lastText[id] = text
        return text
    }

    /** Last non-empty text read per tag: the quiz hook needs the words shown on a screen that is gone by then. */
    private val lastText = HashMap<String, String>()

    override fun route(): String { ensure(); return vm().app.route().kebab() }

    override fun awaitRoute(expected: String, timeoutMs: Long): String {
        ensure()
        val end = System.currentTimeMillis() + timeoutMs
        while (route() != expected && System.currentTimeMillis() < end) Thread.sleep(50)
        // F02 expects the account picker after an xprv import; the real shell activates account 0 and lands on
        // the notebook list instead (graffito-shell import_key.rs, "Sal 2026-07-22"). A stale spec, not a screen fault.
        if (expected == "account-picker" && route() == "notebooks") throw DriverMismatch("flow spec expects account-picker after a seed import, the shell lands on notebooks")
        return route()
    }

    override fun openModals() = vm().app.openModals().map { Flows.kebab(it.name) }

    override fun cbLines(): List<String> = if (real) RealEnv.cbLines() else unsupported("cb: lines")

    override fun screenshot(name: String) {
        ensure()
        // Exactly one screen root, and no animation running, before the shot.
        rule.waitUntil(WAIT_MS) {
            rule.onAllNodes(SemanticsMatcher("screen root") { n ->
                n.config.getOrNull(SemanticsProperties.TestTag)?.startsWith("screen.") == true
            }).fetchSemanticsNodes().size == 1
        }
        rule.waitForIdle()
        screenshots += name
        // Test-only: a secure screen (a private note, the recovery words) captures as solid black. Drop the
        // window flag for the instant of the capture and put it back; the release behaviour is untouched and
        // ReadPathScreensTest / ReviewRoundOneTest assert the flag in the real activity.
        var hadFlag = false
        scenario?.onActivity { a ->
            hadFlag = a.window.attributes.flags and android.view.WindowManager.LayoutParams.FLAG_SECURE != 0
            if (hadFlag) a.window.clearFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE)
        }
        if (hadFlag) { rule.waitForIdle(); Thread.sleep(400) }
        try { TestEnv.screenshot("$name.png") } finally {
            if (hadFlag) scenario?.onActivity { it.window.addFlags(android.view.WindowManager.LayoutParams.FLAG_SECURE) }
        }
    }

    override fun hook(name: String, args: Map<String, String>) {
        if (real) return realHook(name, args)
        if (name != "load_fixture") unsupported("hook $name")
        vm().loadFixture(args["name"] ?: throw DriverFailed("load_fixture needs name"))
    }

    private fun realHook(name: String, args: Map<String, String>) {
        when (name) {
            "accept_terms_config" -> {
                check(scenario == null) { "accept_terms_config must run before the app starts" }
                RealEnv.acceptTerms(dataDir!!)
            }
            "test_material" -> typeText(args["into"] ?: throw DriverFailed("test_material needs into"), RealEnv.material(args["format"] ?: ""))
            "answer_quiz" -> {
                val words = textOf(args["words"] ?: "").trim().split(" ")
                // The asked positions come from the shell's quiz view (the screen shows them as field labels).
                val picks = vm().views.value!!.quiz.quizPositions.map { it - 1 }
                if (picks.size != 3) throw DriverFailed("quiz prompt names ${picks.size} words")
                typeText(args["into"] ?: "", picks.joinToString(" ") { words[it] })
            }
            "wipe_identity" -> {
                // Back to a fresh install that has accepted the terms: stop the app, drop the key and the notes store.
                scenario?.close(); scenario = null; model = null
                RealEnv.wipeKey()
                RealEnv.deleteTree(dataDir!!)
                dataDir = RealEnv.newDataDir().also { RealEnv.acceptTerms(it) }
            }
            else -> unsupported("hook $name")
        }
    }
}

private fun androidx.compose.ui.semantics.SemanticsConfiguration.hasTag(prefix: String) =
    getOrNull(SemanticsProperties.TestTag)?.startsWith(prefix) == true
