package com.byteapps.graffito

import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.graffito_ffi.GraffitoAppInterface

/** Who hears that the user left, and how often: every app once per stop, whichever of the stop and the app comes first. */
class LeavingTheAppTest {
    private val calls = mutableListOf<String>()
    private var app: GraffitoAppInterface? = null
    private val leaving = LeavingTheApp({ app }, {})

    private fun newApp(name: String) = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(GraffitoAppInterface::class.java)) { self, m, args ->
        when (m.name) {
            "enteredBackground" -> { calls += "$name away"; Unit }
            "enteredForeground" -> { calls += "$name back"; Unit }
            "equals" -> self === args[0]
            else -> error("unexpected call: ${m.name}")
        }
    } as GraffitoAppInterface

    @Test fun aStopBetweenTheAppAndItsReadinessIsToldOnce() {
        app = newApp("a")
        leaving.enteredBackground()
        leaving.appReady()
        assertEquals(listOf("a away"), calls)
    }

    @Test fun anAppThatComesAfterTheStopIsToldWhenReady() {
        leaving.enteredBackground()
        assertEquals(emptyList<String>(), calls)
        app = newApp("a")
        leaving.appReady()
        assertEquals(listOf("a away"), calls)
    }

    @Test fun everyStopIsTold() {
        app = newApp("a")
        leaving.appReady()
        repeat(2) { leaving.enteredBackground(); leaving.enteredForeground() }
        assertEquals(listOf("a away", "a back", "a away", "a back"), calls)
    }

    @Test fun anAppThatReplacesAnotherWhileAwayIsToldToo() {
        app = newApp("a")
        leaving.enteredBackground()
        app = null
        app = newApp("b")
        leaving.appReady()
        assertEquals(listOf("a away", "b away"), calls)
    }

    @Test fun anAppThatIsReadyAfterTheReturnIsNotToldOfTheStop() {
        leaving.enteredBackground()
        leaving.enteredForeground()
        app = newApp("a")
        leaving.appReady()
        assertEquals(emptyList<String>(), calls)
    }
}
