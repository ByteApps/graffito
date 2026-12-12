package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.ui.ScreenScaffold
import uniffi.graffito_shell.EntropySourceView
import uniffi.graffito_shell.OnboardingView
import uniffi.graffito_shell.Route

/**
 * The welcome page: a full screen with no top bar (it is the root; back leaves
 * the app). Per the UX review, "Create a new key" (24 words) and "Import a
 * key" are the two choices, a key saved on the device is offered above them,
 * and the shorter phrases sit under "More options". Dice rolls are chosen on
 * the next screen, as in the Slint app.
 */
@Composable
fun OnboardingScreen(
    view: OnboardingView,
    status: String,
    onRestore: () -> Unit,
    onImport: () -> Unit,
    onCreate: (words: Int) -> Unit,
) {
    var more by remember { mutableStateOf(false) }
    Surface(Modifier.fillMaxSize().testTag(Ids.screen(Route.ONBOARDING))) {
        Column(
            Modifier.safeDrawingPadding().imePadding().verticalScroll(rememberScrollState()).padding(24.dp),
            verticalArrangement = Arrangement.spacedBy(12.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Box(
                Modifier.size(56.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primary).clearAndSetSemantics { },
                contentAlignment = Alignment.Center,
            ) {
                Text("₿", style = MaterialTheme.typography.headlineMedium, color = MaterialTheme.colorScheme.onPrimary)
            }
            Text("Graffito", style = MaterialTheme.typography.headlineLarge, textAlign = TextAlign.Center)
            Text(
                "Personal notes on the bitcoin blockchain — permanent, and yours.",
                style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center,
                color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
            if (view.savedKeyPresent) {
                ChoiceCard(
                    "Restore saved key",
                    "A key saved on this device was found. Unlock it to pick up your notebooks where you left off — or ignore this and set up a different key below.",
                    onRestore, Ids.RESTORE_SAVED_KEY, highlight = true,
                )
            }
            ChoiceCard(
                "Create a new key",
                "Recommended — a fresh identity with the strongest 24-word phrase (256-bit), backed up on paper. For everyone without a hardware wallet.",
                { onCreate(24) }, Ids.DOOR_CREATE, highlight = !view.savedKeyPresent,
            )
            ChoiceCard(
                "I already have a key",
                "Any mnemonic, xprv, WIF, or 32-byte hex key — e.g. a BIP-85 child from your hardware wallet. An account xpub imports as watch-only. Type, scan, or open a file.",
                onImport, Ids.DOOR_IMPORT,
            )
            TextButton(onClick = { more = !more }, modifier = Modifier.heightIn(min = 48.dp)) {
                Text(if (more) "Fewer options" else "More options")
            }
            if (more) {
                ChoiceCard(
                    "Create a new 12-word seed",
                    "Shorter phrase (128-bit) — less to write down.",
                    { onCreate(12) }, Ids.DOOR_CREATE,
                )
                ChoiceCard("Create a new 18-word seed", "In between (192-bit).", { onCreate(18) }, Ids.DOOR_CREATE)
            }
            StatusLine(status)
        }
    }
}

/** Where the randomness comes from: the device, or the user's own dice. */
@Composable
fun EntropySourceScreen(
    @Suppress("UNUSED_PARAMETER") view: EntropySourceView,
    wordCount: Int,
    onPick: (String) -> Unit,
    onBack: () -> Unit,
) {
    ScreenScaffold(Route.ENTROPY_SOURCE, "New $wordCount-word seed", onBack) { pad ->
        ScreenColumn(pad) {
            Text(
                "Your seed is just a very large random number. Choose where that randomness comes from.",
                style = MaterialTheme.typography.bodyLarge,
            )
            ChoiceCard("This device", "Uses the device's secure random number generator.", { onPick("device") }, Ids.PICK_ENTROPY_SOURCE, highlight = true)
            ChoiceCard(
                "Dice rolls",
                "You roll a real die and enter each result. The seed is built from your rolls alone — nothing from this device is mixed in — so you can reproduce it yourself with any SHA-256 tool and check it matches.",
                { onPick("dice") }, Ids.PICK_ENTROPY_SOURCE,
            )
            Text(
                "Dice take a few minutes, and they are more responsibility: the seed rests entirely on your rolls rather than on this device's randomness, so a fair die and honest rolls are what keep it strong.",
                style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant,
            )
        }
    }
}
