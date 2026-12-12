package com.byteapps.graffito

import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.test.SemanticsMatcher
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.performClick
import androidx.test.core.app.ActivityScenario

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

    private fun unsupported(what: String): Nothing = throw DriverUnsupported("unsupported by the Compose driver: $what")

    private fun vm(): AppViewModel {
        model?.let { return it }
        throw DriverFailed("no activity launched")
    }

    override fun prepare(pre: FlowPreconditions) {
        val fixture = pre.fixture ?: unsupported("a fresh identity needs the real state machine")
        scenario = ActivityScenario.launch<MainActivity>(TestEnv.intent(fixture)).also { s ->
            s.onActivity { model = it.model }
        }
    }

    fun close() { scenario?.close(); scenario = null; model = null }

    override fun tap(id: String, args: Map<String, String>) {
        if (rule.onAllNodesWithTag(id).fetchSemanticsNodes().isEmpty()) unsupported("tap $id (no such control yet)")
        rule.onNodeWithTag(id).performClick()
    }

    override fun typeText(id: String, text: String) = unsupported("type into $id")

    override fun key(name: String) {
        if (name == "back") TestEnv.systemBack() else unsupported("key $name")
    }

    override fun waitFor(id: String, timeoutMs: Long) {
        try {
            rule.waitUntil(timeoutMs) { rule.onAllNodesWithTag(id).fetchSemanticsNodes().isNotEmpty() }
        } catch (e: androidx.compose.ui.test.ComposeTimeoutException) {
            throw DriverFailed("$id is not shown")
        }
    }

    override fun textOf(id: String): String =
        rule.onNodeWithTag(id).fetchSemanticsNode().config
            .getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text } ?: ""

    override fun route() = vm().app.route().kebab()
    override fun openModals() = vm().app.openModals().map { Flows.kebab(it.name) }
    override fun cbLines(): List<String> = unsupported("cb: lines")

    override fun screenshot(name: String) {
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
        if (name != "load_fixture") unsupported("hook $name")
        vm().loadFixture(args["name"] ?: throw DriverFailed("load_fixture needs name"))
    }
}

private fun androidx.compose.ui.semantics.SemanticsConfiguration.hasTag(prefix: String) =
    getOrNull(SemanticsProperties.TestTag)?.startsWith(prefix) == true
