package com.byteapps.graffito

import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_ffi.accessibilityIds
import uniffi.graffito_ffi.fixtureNames

/**
 * Test tags come only from the bridge's generated identifier list: the typed
 * constants in [Ids] are in it, every route has its `screen.<route>`, and no
 * string literal in the app sources that looks like an identifier is
 * outside it.
 */
class IdentifiersTest {
    private val ids = accessibilityIds()

    @Test
    fun typedConstantsAreGeneratedIds() {
        val unknown = Ids.constants.filterNot { Flows.isKnown(ids, it) }
        assertEquals(emptyList<String>(), unknown)
        val routes = fixtureNames().filterNot { it.startsWith("modal-") || it == "terms-accept" }
        assertEquals(28, routes.size)
        for (r in uniffi.graffito_shell.Route.entries) {
            assertTrue(Ids.screen(r), Flows.isKnown(ids, Ids.screen(r)))
        }
    }

    @Test
    fun appSourcesUseNoOtherIdentifierLiteral() {
        val assets = InstrumentationRegistry.getInstrumentation().context.assets
        val files = mutableListOf<String>()
        fun walk(dir: String) {
            for (n in assets.list(dir).orEmpty()) {
                val p = "$dir/$n"
                if (n.endsWith(".kt")) files += p else walk(p)
            }
        }
        walk("app-sources")
        assertTrue("app sources missing from assets", files.size >= 8)
        val prefixes = ids.map { it.substringBefore('.') }.toSet()
        val literal = Regex("\"([a-z][a-z0-9-]*(?:\\.[a-z0-9<>-]+)+)\"")
        val bad = mutableListOf<String>()
        var seen = 0
        for (f in files) {
            val lines = assets.open(f).bufferedReader().use { it.readLines() }
            for (line in lines) {
                val t = line.trim()
                if (t.startsWith("//") || t.startsWith("*") || t.startsWith("/*")) continue
                for (m in literal.findAll(line)) {
                    val s = m.groupValues[1]
                    if (s.substringBefore('.') !in prefixes) continue
                    seen++
                    if (!Flows.isKnown(ids, s)) bad += "$f: \"$s\""
                }
            }
        }
        assertTrue("scan found no identifier literal at all ($seen)", seen >= Ids.constants.size)
        assertEquals(emptyList<String>(), bad)
    }
}
