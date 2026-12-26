package com.byteapps.graffito

import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_ffi.accessibilityIds
import uniffi.graffito_ffi.fixtureNames

/**
 * Flow specs (docs/plans/native-ui-contracts.md, "Contract 4"): all 14 decode,
 * every identifier is in the list the bridge exports, every route and modal
 * is real, and F14 (the 28-screen tour) runs through the bridge's fixture
 * mode. F1 to F13 need the real state machine: they are decoded and
 * validated here and the runner reports their steps as unsupported. The
 * specs and the checked-in id list are test assets (see build.gradle.kts,
 * copyFlowSpecsForContract). No UI is involved.
 */
class FlowSpecTest {
    private val assets = InstrumentationRegistry.getInstrumentation().context.assets

    private fun text(path: String) = assets.open(path).bufferedReader().use { it.readText() }

    private fun flows(): List<FlowSpec> =
        assets.list("flow-specs/flows").orEmpty().filter { it.endsWith(".json") }.sorted()
            .map { FlowSpec.parse(text("flow-specs/flows/$it")) }

    @Test
    fun allFourteenFlowsDecode() {
        val f = flows()
        assertEquals((1..14).map { "F%02d".format(it) }, f.map { it.id })
        for (x in f) assertTrue(x.id, x.expanded().isNotEmpty())
    }

    @Test
    fun bridgeIdsEqualTheCheckedInList() {
        assertEquals(text("flow-specs/ids.txt").trim().split("\n"), accessibilityIds())
    }

    @Test
    fun everyIdRouteAndModalIsReal() {
        val ids = accessibilityIds()
        val names = fixtureNames()
        val routes = routeFixtureNames().toSet()
        val modals = names.filter { it.startsWith("modal-") }.map { it.removePrefix("modal-") }.toSet()
        assertEquals(28, routes.size)
        val problems = mutableListOf<String>()
        for (f in flows()) for (s in f.expanded()) {
            s.id?.let { if (!Flows.isKnown(ids, it)) problems += "${f.id}: unknown id $it" }
            if (s.kind == "expect_route" && s.route !in routes) problems += "${f.id}: route ${s.route}"
            if (s.kind == "expect_modal" && s.modal !in modals) problems += "${f.id}: modal ${s.modal}"
        }
        assertEquals(emptyList<String>(), problems)
    }

    @Test
    fun globAndPatterns() {
        assertTrue(Flows.glob("door=create words=*", "door=create words=12"))
        assertTrue(!Flows.glob("door=import", "door=import now"))
        assertTrue(Flows.isKnown(listOf("home.note-row.<n>.text"), "home.note-row.7.text"))
        assertTrue(!Flows.isKnown(listOf("home.note-row.<n>.text"), "home.note-row.x.text"))
        assertEquals("import-key", Flows.kebab("IMPORT_KEY"))
        assertEquals("home", Flows.kebab("HOME"))
    }

    @Test
    fun tourRunsAgainstTheBridgeFixtures() {
        val tour = flows().last()
        assertEquals("F14", tour.id)
        val d = BridgeFixtureDriver()
        val r = Flows.run(tour, d)
        assertNull("first failure: ${r.firstFailure()}", r.failedAt)
        assertEquals(112, r.passed)
        assertEquals(28, d.screenshots.size)
    }

    @Test
    fun theGraphicsDriversTextIsTakenOutOfTheLogLines() {
        fun read(vararg l: String) = DriverText().let { d -> l.flatMap { d.take(it) } }
        val gl = "s_glBindAttribLocation: bind attrib 0 name inPosition"
        val lost = "cb: keystore key-lost account=seed reason=alias-missing"
        val next = "cb: unlock key-lost"
        assertEquals("before the line break", listOf(lost, next), read("$lost$gl", "", next))
        assertEquals("instead of the line break", listOf(lost, next), read("$lost$gl", next))
        assertEquals("inside the line", listOf(lost, next), read("cb: keystore key-lost account=$gl", "seed reason=alias-missing", next))
        assertEquals("twice inside it", listOf(lost), read("cb: keystore $gl", "key-lost $gl", "account=seed reason=alias-missing"))
        assertEquals("in front of it", listOf(lost), read(gl, lost))
        assertEquals("untouched", listOf(lost, "", next), read(lost, "", next))
    }

    @Test
    fun expectCbSurvivesALogThatRestarts() {
        val f = FlowSpec.parse("""
            {"id":"T","title":"t","preconditions":{"fresh_identity":false,"node":false,"network":"regtest"},
             "steps":[{"kind":"tap","id":"home.compose-open"},{"kind":"hook","name":"relaunch"},
                      {"kind":"expect_cb","line_pattern":"boot auto-unlock=*","timeout_ms":200}]}
        """.trimIndent())
        val d = object : AppDriver {
            var lines = listOf<String>()
            override fun prepare(pre: FlowPreconditions) {}
            override fun tap(id: String, args: Map<String, String>) { lines = listOf("a", "b", "c") }
            override fun typeText(id: String, text: String) {}
            override fun key(name: String) {}
            override fun waitFor(id: String, timeoutMs: Long) {}
            override fun textOf(id: String) = ""
            override fun route() = "home"
            override fun openModals() = listOf<String>()
            override fun cbLines() = lines
            override fun screenshot(name: String) {}
            override fun hook(name: String, args: Map<String, String>) { if (name == "relaunch") lines = listOf("boot auto-unlock=1") }
        }
        val r = Flows.run(f, d)
        assertNull(r.failedAt)
        assertEquals(3, r.passed)
    }

    @Test
    fun stateFlowsAreUnsupportedNotFaked() {
        for (f in flows().dropLast(1)) {
            val r = Flows.run(f, BridgeFixtureDriver())
            assertNull(f.id, r.failedAt)
            assertEquals(f.id, 0, r.passed)
            assertEquals(f.id, r.results.size, r.unsupported + r.todo)
        }
    }
}

/** Headless driver over the bridge's fixture mode (as FixtureDriver in graffito-flows). */
class BridgeFixtureDriver : AppDriver {
    private var app: GraffitoApp? = null
    val screenshots = mutableListOf<String>()
    private fun unsupported(what: String): Nothing = throw DriverUnsupported("unsupported in fixture mode: $what")
    private fun loaded() = app ?: throw DriverFailed("no fixture loaded")
    private fun load(name: String) { val a = app; if (a == null) app = GraffitoApp.newFixture(name) else a.loadFixture(name) }
    override fun prepare(pre: FlowPreconditions) { load(pre.fixture ?: unsupported("a fresh identity needs the real state machine")) }
    override fun tap(id: String, args: Map<String, String>) = unsupported("tap $id")
    override fun typeText(id: String, text: String) = unsupported("type into $id")
    override fun key(name: String) = unsupported("key $name")
    override fun waitFor(id: String, timeoutMs: Long) {
        if (id.startsWith("screen.")) {
            if ("screen.${Flows.kebab(loaded().route().name)}" == id) return
            throw DriverFailed("$id is not shown")
        }
        unsupported("wait_for $id")
    }
    override fun textOf(id: String): String = unsupported("text of $id")
    override fun route() = Flows.kebab(loaded().route().name)
    override fun openModals() = loaded().openModals().map { Flows.kebab(it.name) }
    override fun cbLines(): List<String> = unsupported("cb: lines")
    override fun screenshot(name: String) { loaded(); screenshots += name }
    override fun hook(name: String, args: Map<String, String>) {
        if (name != "load_fixture") unsupported("hook $name")
        load(args["name"] ?: throw DriverFailed("load_fixture needs name"))
    }
}
