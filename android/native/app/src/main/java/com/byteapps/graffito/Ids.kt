package com.byteapps.graffito

import uniffi.graffito_shell.Route

// Test tags. Every tag is an identifier from the bridge's generated list
// (accessibilityIds(), graffito-shell/tests/snapshots/ids.txt); no other
// string may be used as a tag. IdentifiersTest checks this for the constants
// below and for every string literal in the app sources.

/** `ENTROPY_SOURCE` to `entropy-source`, the form the identifier list uses. */
fun Route.kebab(): String = name.lowercase().replace('_', '-')

object Ids {
    /** Root of a screen: `screen.<route>`. */
    fun screen(route: Route): String = "screen.${route.kebab()}"

    /** The back control: the `UiAction::NavBack` callback. */
    const val NAV_BACK = "ui.nav-back"

    /** Terms: the first-run accept button. */
    const val TERMS_ACCEPT = "terms.accept-terms"

    // Navigation bar items are tagged with the action each one dispatches.
    const val TAB_NOTES = "ui.open-notebooks"
    const val TAB_WALLET = "settings.open-coins"
    const val TAB_SETTINGS = "notebooks.settings-open"

    /** Every constant above, for the identifier test. */
    val constants: List<String> = listOf(NAV_BACK, TERMS_ACCEPT, TAB_NOTES, TAB_WALLET, TAB_SETTINGS)
}
