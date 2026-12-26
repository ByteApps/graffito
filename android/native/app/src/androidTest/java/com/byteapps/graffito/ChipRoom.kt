package com.byteapps.graffito

import androidx.compose.ui.test.hasAnyAncestor
import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.junit4.ComposeTestRule
import androidx.compose.ui.test.performScrollTo

/**
 * The space before the label inside the chip tagged [tag] that reads [label]. A selected choice chip holds its check
 * there (the icon has no semantics of its own), so it has about twice the room of an unselected one. Both lookups are
 * scoped to the tag (a label such as "Custom" is also on other chips); of two like panels, the first.
 */
fun ComposeTestRule.chipLeadingRoom(tag: String, label: String): Float {
    val chip = onAllNodes(hasTestTag(tag) and hasText(label))[0]
    try { chip.performScrollTo() } catch (e: AssertionError) { /* not in a scroll container */ }
    waitForIdle()
    val left = chip.fetchSemanticsNode().boundsInRoot.left
    return onAllNodes(hasText(label) and hasAnyAncestor(hasTestTag(tag)), useUnmergedTree = true)[0].fetchSemanticsNode().boundsInRoot.left - left
}
