package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.filterToOne
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import androidx.compose.ui.test.performScrollTo
import androidx.compose.ui.test.performTextInput
import androidx.test.core.app.ActivityScenario
import java.io.File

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
            real = true
            RealEnv.requireNoKey()
            RealEnv.startCapture()
            dataDir = RealEnv.newDataDir()
            return
        }
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->
            s.onActivity { model = it.model }
        }
    }

    private fun launchReal() {
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.realIntent(dataDir!!.absolutePath)).also { s ->
            s.onActivity { model = it.model }
        }
        rule.waitUntil(10_000) { model!!.ready.value }
    }

    /** The app, launched on first need in real mode. */
    private fun ensure() { if (real && scenario == null) launchReal() }

    fun close() {
        scenario?.close(); scenario = null; model = null
        if (real) { RealEnv.wipeKey(); dataDir?.let { RealEnv.deleteTree(it) } }
    }

    private fun idle() { rule.waitForIdle() }

    /** The node a `tap` means: ids that several controls share are told apart by their argument. */
    private fun target(id: String, args: Map<String, String>): androidx.compose.ui.test.SemanticsNodeInteraction {
        fun byText(t: String) = rule.onAllNodesWithTag(id).filterToOne(hasText(t, substring = true))
        return when (id) {
            "onboarding.door-create" -> {
                val words = args["words"]?.toInt() ?: 24
                if (words == 24) rule.onNodeWithTag(id) else {
                    if (rule.onAllNodesWithTag(id).fetchSemanticsNodes().size < 3) {
                        rule.onNodeWithText("More options").performScrollTo().performClick()
                        rule.onNodeWithText("12 or 18 words").performClick()
                    }
                    rule.onAllNodesWithTag(id).filterToOne(hasText("$words words"))
                }
            }
            "entropy-source.pick-entropy-source" -> byText(if (args["source"] == "dice") "Dice rolls" else "This device")
            "account-picker.pick-account" -> rule.onNodeWithTag(Ids.accountRow(args["index"]?.toInt() ?: 0))
            "account-picker.accounts-page" -> byText(if ((args["delta"]?.toInt() ?: 1) < 0) "Prev" else "Next")
            else -> rule.onNodeWithTag(id)
        }
    }

    override fun tap(id: String, args: Map<String, String>) {
        ensure()
        if (rule.onAllNodesWithTag(id).fetchSemanticsNodes().isEmpty()) {
            // A real app moves on its own thread: give the control a moment before calling it missing.
            if (real) try { rule.waitUntil(5_000) { rule.onAllNodesWithTag(id).fetchSemanticsNodes().isNotEmpty() } } catch (e: Exception) {}
            if (rule.onAllNodesWithTag(id).fetchSemanticsNodes().isEmpty()) unsupported("tap $id (no such control yet)")
        }
        // A control that is disabled until the shell catches up (dice: "Create seed") is waited for.
        if (real) try {
            rule.waitUntil(5_000) {
                rule.onAllNodesWithTag(id).fetchSemanticsNodes().firstOrNull()
                    ?.config?.contains(androidx.compose.ui.semantics.SemanticsProperties.Disabled) == false
            }
        } catch (e: Exception) {}
        val n = target(id, args)
        try { n.performScrollTo() } catch (e: Exception) { /* not in a scroll container */ }
        n.performClick()
        idle()
    }

    override fun typeText(id: String, text: String) {
        ensure()
        val n = rule.onNodeWithTag(id)
        try { n.performScrollTo() } catch (e: Exception) {}
        n.performTextInput(text)
        idle()
    }

    override fun key(name: String) {
        if (name == "back") TestEnv.systemBack() else unsupported("key $name")
    }

    override fun waitFor(id: String, timeoutMs: Long) {
        ensure()
        try {
            rule.waitUntil(timeoutMs) { rule.onAllNodesWithTag(id).fetchSemanticsNodes().isNotEmpty() }
        } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
            throw DriverFailed("$id is not shown")
        }
    }

    override fun textOf(id: String): String {
        ensure()
        if (rule.onAllNodesWithTag(id).fetchSemanticsNodes().isEmpty()) {
            try { rule.waitUntil(5_000) { rule.onAllNodesWithTag(id).fetchSemanticsNodes().isNotEmpty() } } catch (e: Exception) {}
            if (rule.onAllNodesWithTag(id).fetchSemanticsNodes().isEmpty()) {
                // A control of a screen that is still a placeholder is not a failure of this build's screens.
                if (id.substringBefore('.') !in builtScreens && id.substringBefore('.') != "ui") unsupported("text of $id (screen not built yet)")
                throw DriverFailed("$id is not shown")
            }
        }
        return rule.onNodeWithTag(id).fetchSemanticsNode().config
            .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""
    }

    override fun route(): String { ensure(); return vm().app.route().kebab() }

    override fun awaitRoute(expected: String, timeoutMs: Long): String {
        ensure()
        val end = System.currentTimeMillis() + timeoutMs
        while (route() != expected && System.currentTimeMillis() < end) Thread.sleep(50)
        return route()
    }

    override fun openModals() = vm().app.openModals().map { Flows.kebab(it.name) }

    override fun cbLines(): List<String> = if (real) RealEnv.cbLines() else unsupported("cb: lines")

    override fun screenshot(name: String) {
        ensure()
        // Exactly one screen root, and no animation running, before the shot.
        rule.waitUntil(5_000) {
            rule.onAllNodes(SemanticsMatcher("screen root") { n ->
                n.config.getOrNull(SemanticsProperties.TestTag)?.startsWith("screen.") == true
            }).fetchSemanticsNodes().size == 1
        }
        rule.waitForIdle()
        screenshots += name
        TestEnv.screenshot("$name.png")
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
                val picks = Regex("#(\\d+)").findAll(textOf(args["prompt"] ?: "")).map { it.groupValues[1].toInt() - 1 }.toList()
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
