package com.byteapps.graffito

import androidx.compose.ui.test.hasTestTag
import androidx.compose.ui.test.hasText
import androidx.compose.ui.test.isEnabled
import androidx.compose.ui.test.junit4.ComposeTestRule

/**
 * The public test phrases are published ones, so the shell stops an import of one with a question before anything
 * else: this answers it with "Use it anyway", and returns when that question is gone (the replace question may follow).
 */
fun ComposeTestRule.useItAnyway(timeoutMillis: Long = 30_000) {
    val button = hasTestTag(Ids.IMPORT_QUESTION_ACCEPT) and hasText("Use it anyway")
    // The yes of a question waits a moment before it can be tapped.
    waitUntil(timeoutMillis) { onAllNodes(button and isEnabled()).fetchSemanticsNodes().size == 1 }
    onNode(button).settledClick(this)
    waitUntil(timeoutMillis) { onAllNodes(button).fetchSemanticsNodes().isEmpty() }
}
