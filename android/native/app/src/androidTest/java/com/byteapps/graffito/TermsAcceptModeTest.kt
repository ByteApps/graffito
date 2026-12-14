package com.byteapps.graffito

import androidx.compose.ui.test.assertIsDisplayed
import androidx.compose.ui.test.junit4.createComposeRule
import androidx.compose.ui.test.onAllNodesWithTag
import androidx.compose.ui.test.onNodeWithTag
import androidx.compose.ui.test.onNodeWithText
import androidx.compose.ui.test.performClick
import com.byteapps.graffito.ui.GraffitoContent
import com.byteapps.graffito.ui.GraffitoTheme
import com.byteapps.graffito.ui.ScreenViews
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.TermsAction

/**
 * Terms in first-run accept mode: the stateless [GraffitoContent] with the
 * `terms-accept` fixture's views and a recording dispatch.
 */
class TermsAcceptModeTest {
    @get:Rule val rule = createComposeRule()

    @Test
    fun acceptScreenShowsGateAndSendsAcceptTermsOnly() {
        val app = GraffitoApp.newFixture("terms-accept")
        val ui = app.ui()
        val sent = mutableListOf<Action>()
        rule.setContent {
            GraffitoTheme {
                GraffitoContent(ScreenViews.of(app), sent::add)
            }
        }
        rule.onNodeWithTag(Ids.screen(Route.TERMS)).assertIsDisplayed()
        rule.onNodeWithText("Before you start").assertIsDisplayed()
        rule.onNodeWithText(app.terms().disclaimerBody).assertIsDisplayed()
        // Accepting is the only way on: no back control.
        assertEquals(0, rule.onAllNodesWithTag(Ids.NAV_BACK).fetchSemanticsNodes().size)
        rule.onNodeWithTag(Ids.TERMS_ACCEPT).assertIsDisplayed().settledClick(rule)
        assertEquals(listOf<Action>(Action.Terms(TermsAction.ACCEPT_TERMS)), sent)
    }
}
