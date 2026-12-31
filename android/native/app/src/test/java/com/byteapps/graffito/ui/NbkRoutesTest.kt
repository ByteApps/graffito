package com.byteapps.graffito.ui

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import uniffi.graffito_shell.Route

/** The new notebooks at the root of the app: which tab they are on, its name, and which page is kept out of captures. */
class NbkRoutesTest {
    @Test fun theListIsOnTheFirstTabAndItsPagesAreOnNone() {
        assertEquals(Tab.Notes, Tab.of(Route.NBK_LIST))
        assertEquals(null, Tab.of(Route.NBK_NOTEBOOK))
        assertEquals(null, Tab.of(Route.NBK_ADD_BITCOIN))
    }

    @Test fun onlyTheSecondTabHasAnotherNameWithTheNewNotebooks() {
        assertEquals(listOf("Notes", "Wallet", "Settings"), Tab.entries.map { it.label(newNotebooks = false) })
        assertEquals(listOf("Notes", "Bitcoin", "Settings"), Tab.entries.map { it.label(newNotebooks = true) })
    }

    @Test fun onlyTheOpenNotebookIsSecureForThePrivateTextInIt() {
        assertTrue(isSecureRoute(Route.NBK_NOTEBOOK, notePrivate = false, nbkPrivate = true))
        assertFalse(isSecureRoute(Route.NBK_NOTEBOOK, notePrivate = false, nbkPrivate = false))
        // The other private flags are about other screens.
        assertFalse(isSecureRoute(Route.NBK_NOTEBOOK, notePrivate = true, composePrivate = true, confirmShowsNote = true, nbkPrivate = false))
        for (r in Route.entries - Route.NBK_NOTEBOOK - SECURE_ROUTES) {
            assertFalse("$r", isSecureRoute(r, notePrivate = false, nbkPrivate = true))
        }
    }

    /** Each page of writing by its own view. */
    @Test fun aDraftAndAReviewAreSecureForTheirOwnPrivateText() {
        for (r in Route.entries - SECURE_ROUTES) {
            assertEquals("$r", r == Route.NBK_WRITE, isSecureRoute(r, notePrivate = false, nbkWritePrivate = true))
            assertEquals("$r", r == Route.NBK_REVIEW, isSecureRoute(r, notePrivate = false, nbkReviewPrivate = true))
        }
        for (r in listOf(Route.NBK_WRITE, Route.NBK_REVIEW, Route.NBK_SENT, Route.NBK_FASTER)) assertEquals("$r is a page over the tabs", null, Tab.of(r))
    }
}
