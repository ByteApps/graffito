package com.byteapps.graffito

import java.lang.reflect.Proxy
import org.junit.Assert.assertEquals
import org.junit.Test
import uniffi.graffito_ffi.GraffitoAppInterface
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.UiAction

/**
 * Who hears that the user left, and how often: every app once per stop, whichever of the stop and the app comes first.
 * And that the screen lock is told before the return. Without an answer about it ([canAsk] null) nothing is told.
 */
class LeavingTheAppTest {
    private val calls = mutableListOf<String>()
    private var app: GraffitoAppInterface? = null
    private var canAsk: Boolean? = null
    private val leaving = LeavingTheApp({ app }, { canAsk }, {})

    private fun newApp(name: String) = Proxy.newProxyInstance(javaClass.classLoader, arrayOf(GraffitoAppInterface::class.java)) { self, m, args ->
        when (m.name) {
            "enteredBackground" -> { calls += "$name away"; Unit }
            "enteredForeground" -> { calls += "$name back"; Unit }
            "dispatch" -> { calls += "$name lock=${((args[0] as Action.Ui).v1 as UiAction.SetCanAskToUnlock).v1}"; Unit }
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

    @Test fun aReturnTellsTheScreenLockOfNowAndThenTheReturn() {
        app = newApp("a")
        for (now in listOf(true, false, false, true)) {
            leaving.enteredBackground()
            calls.clear()
            canAsk = now
            leaving.enteredForeground()
            assertEquals(listOf("a lock=$now", "a back"), calls)
        }
    }

    @Test fun withoutAnAnswerAboutTheScreenLockOnlyTheReturnIsTold() {
        app = newApp("a")
        canAsk = true
        leaving.appReady()
        canAsk = null
        leaving.enteredBackground()
        leaving.enteredForeground()
        assertEquals(listOf("a lock=true", "a away", "a back"), calls)
    }

    @Test fun aStartWithoutAnAnswerDoesNotSayThatThereIsNoScreenLock() {
        assertEquals(listOf(true, true, false), listOf(null, true, false).map(::canAskAtStart))
    }

    @Test fun anAppThatIsReadyAfterTheReturnHearsOfTheScreenLockOfNow() {
        canAsk = true
        leaving.enteredForeground()
        assertEquals("no app to tell", emptyList<String>(), calls)
        canAsk = false
        app = newApp("a")
        leaving.appReady()
        assertEquals(listOf("a lock=false"), calls)
    }
}
