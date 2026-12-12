package com.byteapps.graffito.ui.screens

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.filled.Create
import androidx.compose.material3.Button
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.Icon
import androidx.compose.material3.OutlinedButton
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
 * The welcome page (the approved mockup): the app mark, name and tagline at
 * the top; at the bottom a saved-key row when the shell found one, the
 * primary "Create my key" (24 words), "I already have a key", and "More
 * options" with the 12/18-word phrases and the dice. It is the root: back
 * leaves the app.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
fun OnboardingScreen(
    view: OnboardingView,
    status: String,
    onRestore: () -> Unit,
    onImport: () -> Unit,
    onCreate: (words: Int) -> Unit,
    onDice: () -> Unit,
) {
    var more by remember { mutableStateOf(false) }
    var wordsMenu by remember { mutableStateOf(false) }
    Surface(Modifier.fillMaxSize().testTag(Ids.screen(Route.ONBOARDING))) {
        Column(Modifier.safeDrawingPadding().imePadding().padding(horizontal = 24.dp, vertical = 24.dp)) {
            Column(
                Modifier.weight(1f).verticalScroll(rememberScrollState()).fillMaxWidth(),
                horizontalAlignment = Alignment.CenterHorizontally,
                verticalArrangement = Arrangement.spacedBy(12.dp),
            ) {
                Spacer(Modifier.height(48.dp))
                Box(
                    Modifier.size(96.dp).clip(RoundedCornerShape(32.dp)).background(MaterialTheme.colorScheme.primaryContainer)
                        .clearAndSetSemantics { },
                    contentAlignment = Alignment.Center,
                ) {
                    Icon(Icons.Filled.Create, contentDescription = null, tint = MaterialTheme.colorScheme.onPrimaryContainer, modifier = Modifier.size(48.dp))
                }
                Text("Graffito", style = MaterialTheme.typography.displaySmall, textAlign = TextAlign.Center)
                Text(
                    "Write notes that live on Bitcoin.", style = MaterialTheme.typography.bodyLarge,
                    color = MaterialTheme.colorScheme.onSurfaceVariant, textAlign = TextAlign.Center,
                )
            }
            Column(Modifier.fillMaxWidth().padding(top = 12.dp), verticalArrangement = Arrangement.spacedBy(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                StatusLine(status)
                if (view.savedKeyPresent) {
                    Surface(shape = RoundedCornerShape(16.dp), color = MaterialTheme.colorScheme.surfaceContainer, modifier = Modifier.fillMaxWidth()) {
                        Row(Modifier.padding(start = 16.dp, top = 4.dp, bottom = 4.dp, end = 8.dp), verticalAlignment = Alignment.CenterVertically) {
                            Text("A saved key was found on this phone", Modifier.weight(1f), style = MaterialTheme.typography.bodyMedium)
                            TextButton(onClick = onRestore, modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.RESTORE_SAVED_KEY)) { Text("Use it") }
                        }
                    }
                }
                Button(onClick = { onCreate(24) }, modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.DOOR_CREATE)) { Text("Create my key") }
                OutlinedButton(onClick = onImport, modifier = Modifier.fillMaxWidth().heightIn(min = 56.dp).testTag(Ids.DOOR_IMPORT)) { Text("I already have a key") }
                TextButton(onClick = { more = !more }, modifier = Modifier.heightIn(min = 48.dp)) { Text("More options") }
                if (more) {
                    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                        Box {
                            FilledTonalButton(onClick = { wordsMenu = true }, modifier = Modifier.heightIn(min = 48.dp)) { Text("12 or 18 words") }
                            DropdownMenu(expanded = wordsMenu, onDismissRequest = { wordsMenu = false }) {
                                for (n in listOf(12, 18)) {
                                    DropdownMenuItem(
                                        text = { Text("$n words") },
                                        onClick = { wordsMenu = false; onCreate(n) },
                                        modifier = Modifier.heightIn(min = 48.dp).testTag(Ids.DOOR_CREATE),
                                    )
                                }
                            }
                        }
                        FilledTonalButton(onClick = onDice, modifier = Modifier.heightIn(min = 48.dp)) { Text("Roll dice") }
                    }
                }
            }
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
