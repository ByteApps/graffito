package com.byteapps.graffito.ui.screens.nbk

import android.content.ClipboardManager
import android.content.Context
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Icon
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.ExcludeFromAutofill
import com.byteapps.graffito.ui.FolderIcon
import com.byteapps.graffito.ui.MainButton
import com.byteapps.graffito.ui.PasteIcon
import com.byteapps.graffito.ui.ScreenScaffold
import com.byteapps.graffito.ui.SecureWindow
import com.byteapps.graffito.ui.WithSensitiveToolbar
import com.byteapps.graffito.ui.screens.ActionGuard
import com.byteapps.graffito.ui.screens.rememberActionGuard
import com.byteapps.graffito.ui.screens.screenMargin
import com.byteapps.graffito.ui.secretKeyboard
import uniffi.graffito_ffi.ViewSection
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.NbkAction
import uniffi.graffito_shell.NbkAddAs
import uniffi.graffito_shell.NbkAddContactView
import uniffi.graffito_shell.NbkFields
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkLooked
import uniffi.graffito_shell.NbkNotAccepted
import uniffi.graffito_shell.NbkPerson
import uniffi.graffito_shell.NbkUnfinished
import uniffi.graffito_shell.NbkWayOut
import uniffi.graffito_shell.NbkWhyAsked
import uniffi.graffito_shell.Route

/**
 * "Add contact": a card that came in, pasted, typed or as a file. The shell looks at it, and says what it is; it is added only with a button that
 * stands beside its check words.
 *
 * A recovery phrase or a key can be pasted here by mistake. So the page is always kept out of screenshots and of autofill, what is typed is only in
 * memory ([NbkSecretField]), and it is gone from here as soon as it was handed over or the app is left.
 */
@Composable
fun NbkAddContactScreen(view: NbkAddContactView, list: NbkListView, dispatch: (Action) -> Unit, secureWindow: SecureWindow, onBack: () -> Unit, leaving: Boolean = false) =
    NbkPage(view, leaving, secureWindow, mayStillShow = { notebooksAreOpen(list) }, isPrivate = { true }) { drawn ->
        AddContactPage(drawn, hasNotebook = list.rows.isNotEmpty() || list.archived.isNotEmpty(), if (leaving) NOTHING_SENT else dispatch, if (leaving) ({}) else onBack, leaving)
    }

@Composable
private fun AddContactPage(view: NbkAddContactView, hasNotebook: Boolean, dispatch: (Action) -> Unit, onBack: () -> Unit, leaving: Boolean) {
    // Not a function: see [NbkWriteScreen].
    val send = { a: NbkAction -> dispatch(Action.Nbk(a)) }
    // The picker can close without a card, and that must not hold up the other buttons.
    val opening = rememberActionGuard(ViewSection.NBK_ADD_CONTACT)
    val guard = rememberActionGuard(ViewSection.NBK_ADD_CONTACT)
    val typing = view.fields == NbkFields.TYPING
    // Not saved, on purpose: see the class. The card is never taken from the view: it was handed over.
    val given = remember { NbkSecretField() }
    given.follow(typing && !leaving, NOTHING_TYPED)
    ClearWhenTheAppIsLeft(given) // a file that is being picked comes from the shell
    // Another card comes with another name.
    val name = remember(view.card) { NbkSecretField() }
    name.follow(typing && !leaving && view.card.isNotEmpty(), view.contactName)
    val looked = view.looked
    val asks = looked is NbkLooked.Asks && view.card.isNotEmpty() && view.words.words.size == 8
    val scroll = rememberScrollState()
    // A button to add it was tapped, and why it did not stands at the head of the page.
    var asked by remember { mutableStateOf(false) }
    LaunchedEffect(view.notice) { if (asked && !view.notice.isEmpty()) { asked = false; scroll.animateScrollTo(0) } }
    ExcludeFromAutofill()

    // Not behind the guard: what is no card changes nothing on the page when it comes twice. Nothing is given once it was handed over.
    val look = { text: RedactedSecret -> if (!text.isEmpty()) { given.clear(); send(NbkAction.CardText(text)) } }
    // The same card once more. One from a file is not there any more: then the file is opened again.
    val again = (view.notice.wayOut == NbkWayOut.TRY_AGAIN || looked is NbkLooked.LookAgain) && !view.cardText.isEmpty()
    // That card stands on the page by its name until it is in a block, or the owner drops it. Then there is a field again.
    val waits = typing && hasNotebook && looked is NbkLooked.NotAccepted && (looked.why as? NbkNotAccepted.Unfinished)?.why == NbkUnfinished.WAITS_FOR_A_BLOCK
    val takesCard = typing && hasNotebook && !waits && (looked is NbkLooked.NotAsked || looked is NbkLooked.NotAccepted || looked is NbkLooked.LookAgain)
    val large = LocalDensity.current.fontScale >= 1.5f
    val add = { with: NbkAddAs -> asked = true; guard.run { send(NbkAction.AddCard(view.card, with)) } }

    ScreenScaffold(
        Route.NBK_ADD_CONTACT, "Add contact", onBack, compact = true,
        bottomBar = {
            when {
                !typing || looked is NbkLooked.Looking -> Unit
                asks -> NbkButtonsBar {
                    view.buttons.firstOrNull()?.let { MainButton({ add(it.add) }, Modifier.wideButton(Ids.nbkAdd(0))) { Text(it.label, textAlign = TextAlign.Center) } }
                    // At a large font they stand at the end of the page: here they would leave no room for the words.
                    if (!large) OtherWays(view, add, onBack)
                }
                waits -> NbkButtonsBar {
                    val drop = { send(NbkAction.CardText(NOTHING_TYPED)) }
                    // One that was behind a note is checked again from there.
                    if (again) MainButton({ look(view.cardText) }, Modifier.wideButton()) { Text(view.notice.button, textAlign = TextAlign.Center) }
                    else if (view.leaveButton.isNotEmpty()) MainButton(onBack, Modifier.wideButton(Ids.NBK_GO_BACK)) { Text(view.leaveButton, textAlign = TextAlign.Center) }
                    TextButton(drop, Modifier.wideButton()) { Text("Add another card", textAlign = TextAlign.Center) }
                }
                takesCard -> NbkButtonsBar {
                    if (!again && given.value.text.isBlank()) NbkBody("Paste or type a card first.")
                    if (again && given.value.text.isBlank()) MainButton({ look(view.cardText) }, Modifier.wideButton()) { Text(view.notice.button.ifEmpty { "Check again" }, textAlign = TextAlign.Center) }
                    else MainButton({ look(given.secret()) }, Modifier.wideButton(), enabled = given.value.text.isNotBlank()) { Text("Check card", textAlign = TextAlign.Center) }
                }
                else -> NbkButtonsBar {
                    val person = personOf(looked)
                    if (person == null) MainButton(onBack, Modifier.wideButton(Ids.NBK_GO_BACK)) { Text("Go back", textAlign = TextAlign.Center) }
                    else {
                        MainButton({ send(NbkAction.OpenContact(person.contact)) }, Modifier.wideButton(Ids.NBK_OPEN_CONTACT)) { Text("Open ${person.name}", style = MaterialTheme.typography.labelLarge.forNames(), textAlign = TextAlign.Center) }
                    }
                }
            }
        },
    ) { pad ->
        Column(
            Modifier.fillMaxSize().padding(pad).verticalScroll(scroll).padding(PaddingValues(vertical = 12.dp)),
            verticalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            val side = Modifier.fillMaxWidth().padding(horizontal = screenMargin())
            // What it says to try again is the button below.
            val notice = if (view.notice.wayOut == NbkWayOut.TRY_AGAIN) view.notice.withoutButton() else view.notice
            if (!typing) {
                if (notice.isEmpty()) NbkWorking("One moment…") else NbkNoticeBlock(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, null)) { wayOutAction(notice.wayOut, null)?.let(dispatch) }
                return@Column
            }
            if (!notice.isEmpty()) NbkNoticeCard(notice, Ids.NBK_CARD_NOTICE, wayOutTag(notice.wayOut, null)) { wayOutAction(notice.wayOut, null)?.let(dispatch) }
            // A card that is there already says it itself.
            if (!asks) view.whose?.let { NbkLarge("For your contact ${it.name}.", side) }
            if (asks) {
                AskedCard(view, name, side) { send(NbkAction.ContactName(it)) }
                if (large) Column(side, verticalArrangement = Arrangement.spacedBy(4.dp)) { OtherWays(view, add, onBack) }
                return@Column
            }
            if (looked is NbkLooked.Looking) NbkWorking(view.title) { CircularProgressIndicator(Modifier.size(24.dp)) }
            else if (view.title != ADD_CONTACT) NbkHeadline(view.title, side)
            if (looked !is NbkLooked.NotAsked || hasNotebook) NbkLarge(view.text, side)
            if (takesCard) CardInput(given, opening, side, look) { send(NbkAction.CardFile) }
        }
    }
}

private val NOTHING_TYPED = RedactedSecret("")
internal const val ADD_CONTACT = "Add contact"

/** Whom a card that cannot be added is of. */
private fun personOf(looked: NbkLooked): NbkPerson? = when (looked) {
    is NbkLooked.AlreadyHeld -> looked.person
    is NbkLooked.OfContact -> looked.person
    is NbkLooked.Takes -> looked.person
    is NbkLooked.NotAsked, is NbkLooked.Looking, is NbkLooked.YourOwn, is NbkLooked.Asks, is NbkLooked.NotAccepted, is NbkLooked.LookAgain -> null
}

/** A card that needs an answer: what speaks against it first, then the name it gets, and its words. */
@Composable
private fun AskedCard(view: NbkAddContactView, name: NbkSecretField, side: Modifier, onName: (RedactedSecret) -> Unit) {
    if (view.sameName != null && view.whose == null) NbkCardBox(view.title) {
        NbkBody(view.text)
        if (view.sameNameText != view.text) NbkBody(view.sameNameText)
    } else {
        if (view.title != ADD_CONTACT) NbkHeadline(view.title, side)
        NbkLarge(view.text, side)
        if (view.sameName != null) NbkCardBox("") { NbkBody(view.sameNameText) }
    }
    if (view.whyText.isNotEmpty()) NbkCardBox("") { NbkBody(view.whyText) }
    if (view.sameKeys) NbkBody(SAME_KEYS, side)
    // One that had it before is said above.
    if (view.cardHasProof == false && view.why != NbkWhyAsked.WithoutProof) NbkBody(NO_PROOF, side)
    // The next card of a contact keeps the name that is there.
    if (view.whose == null) NbkNameField(name, if (view.sameName == null) "Name for this contact" else "Name for this new contact", view.contactNameNote, side.testTag(Ids.NBK_CONTACT_NAME), onTyped = onName)
    NbkOutlined {
        Text(view.wordsTitle, Modifier.semantics { heading() }, style = MaterialTheme.typography.titleMedium)
        NbkBody(view.wordsText)
        NbkWords(view.words)
        NbkBody(view.wordsDetail)
    }
}

/** All but the main button: to add it without comparing, with what that means, and not to add it. */
@Composable
private fun OtherWays(view: NbkAddContactView, add: (NbkAddAs) -> Unit, onBack: () -> Unit) {
    view.buttons.drop(1).forEachIndexed { n, it ->
        TextButton({ add(it.add) }, Modifier.wideButton(Ids.nbkAdd(n + 1))) { Text(it.label, textAlign = TextAlign.Center) }
    }
    if (view.withoutText.isNotEmpty()) Text(view.withoutText, style = MaterialTheme.typography.bodySmall, color = MaterialTheme.colorScheme.onSurfaceVariant)
    if (view.leaveButton.isNotEmpty()) TextButton(onBack, Modifier.wideButton(Ids.NBK_GO_BACK)) { Text(view.leaveButton, textAlign = TextAlign.Center) }
}

/** Where a card comes in. What is pasted with the button goes to the shell and is never in the field. */
@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun CardInput(field: NbkSecretField, opening: ActionGuard, side: Modifier, look: (RedactedSecret) -> Unit, onFile: () -> Unit) {
    val context = LocalContext.current
    var nothing by remember { mutableStateOf(false) }
    val type = { v: TextFieldValue -> nothing = false; field.type(v); Unit }
    WithSensitiveToolbar(true, { field.value }, type) {
        OutlinedTextField(
            field.value, type, side.testTag(Ids.NBK_CARD_TEXT), label = { Text("Contact card or its link") }, minLines = 2, maxLines = 4, keyboardOptions = secretKeyboard(),
            supportingText = if (nothing) ({ Text("Nothing to paste. Copy the card first.", Modifier.semantics { liveRegion = LiveRegionMode.Polite }) }) else null,
        )
    }
    FlowRow(side, horizontalArrangement = Arrangement.spacedBy(12.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        WithIcon("Paste", PasteIcon) { pasted(context).let { nothing = it.isEmpty(); look(it) } }
        WithIcon("Open a file", FolderIcon, Ids.NBK_CARD_FILE) { opening.run(onFile) }
    }
}

/** An outlined button with an icon before its label. */
@Composable
internal fun WithIcon(label: String, icon: ImageVector, tag: String = "", onClick: () -> Unit) =
    OutlinedButton(onClick, Modifier.heightIn(min = 48.dp).then(if (tag.isEmpty()) Modifier else Modifier.testTag(tag))) {
        Icon(icon, contentDescription = null, Modifier.padding(end = ButtonDefaults.IconSpacing).size(ButtonDefaults.IconSize))
        Text(label)
    }

/** The text on the clipboard, as a secret at once. Read only at a tap; empty when there is none. */
internal fun pasted(context: Context): RedactedSecret {
    val clip = context.getSystemService(ClipboardManager::class.java)?.primaryClip
    return RedactedSecret(clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.text?.toString()?.trim().orEmpty())
}
