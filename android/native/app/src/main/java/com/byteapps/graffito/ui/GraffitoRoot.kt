package com.byteapps.graffito.ui

import com.byteapps.graffito.ui.screens.screenMargin
import com.byteapps.graffito.ui.MainButton
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.material3.Button
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Snackbar
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import com.byteapps.graffito.AppViewModel
import com.byteapps.graffito.Ids
import com.byteapps.graffito.RedactedSecret
import com.byteapps.graffito.ui.screens.ActivityCallbacks
import com.byteapps.graffito.ui.screens.PQ_REPLACE_CANCEL_ACTION
import com.byteapps.graffito.ui.screens.PQ_REPLACE_CONFIRM_ACTION
import com.byteapps.graffito.ui.screens.PQ_BACKUP_COPY_ACTION
import com.byteapps.graffito.ui.screens.PQ_EXPORTED_COPY_ACTION
import com.byteapps.graffito.ui.screens.PQ_EXPORT_REVEAL_ACTION
import com.byteapps.graffito.ui.screens.PqBackupConfirmDialog
import com.byteapps.graffito.ui.screens.PqExportPrivateDialog
import com.byteapps.graffito.ui.screens.PqReplaceConfirmDialog
import com.byteapps.graffito.ui.screens.PrivateKeysScreen
import com.byteapps.graffito.ui.screens.QuantumKeysScreen
import com.byteapps.graffito.ui.screens.privateKeyCopyAction
import com.byteapps.graffito.ui.screens.ActivityScreen
import com.byteapps.graffito.ui.screens.BumpDialog
import com.byteapps.graffito.ui.screens.HomeScreen
import com.byteapps.graffito.ui.screens.CoinsCallbacks
import com.byteapps.graffito.ui.screens.CoinsScreen
import com.byteapps.graffito.ui.screens.SweepScreen
import com.byteapps.graffito.ui.screens.ComposeScreen
import com.byteapps.graffito.ui.screens.ConfirmScreen
import com.byteapps.graffito.ui.screens.OversizeDialog
import com.byteapps.graffito.ui.screens.PayFromScreen
import com.byteapps.graffito.ui.screens.NbRenameDialog
import com.byteapps.graffito.ui.screens.NoteCallbacks
import com.byteapps.graffito.ui.screens.NoteScreen
import com.byteapps.graffito.ui.screens.NotebooksScreen
import com.byteapps.graffito.ui.screens.PublicKeysScreen
import com.byteapps.graffito.ui.screens.ContactsCallbacks
import com.byteapps.graffito.ui.screens.ScannerWindow
import com.byteapps.graffito.ui.screens.ContactsScreen
import com.byteapps.graffito.ui.screens.RemoveContactDialog
import com.byteapps.graffito.ui.screens.RenameContactDialog
import com.byteapps.graffito.ui.screens.ResetConfirmDialog
import com.byteapps.graffito.ui.screens.AskGoogleBackupDialog
import com.byteapps.graffito.ui.screens.GoogleBackupCard
import com.byteapps.graffito.ui.screens.GoogleBackupSnackbar
import com.byteapps.graffito.ui.screens.RemoveOtherGoogleBackupDialog
import com.byteapps.graffito.ui.screens.ReplaceGoogleBackupDialog
import com.byteapps.graffito.ui.screens.RestoreFromBackupDialog
import com.byteapps.graffito.ui.screens.isNoLockToast
import com.byteapps.graffito.ui.screens.openScreenLockSetting
import com.byteapps.graffito.ui.screens.SettingsScreen
import uniffi.graffito_shell.ComposeAction
import uniffi.graffito_shell.ContactsAction
import com.byteapps.graffito.ui.screens.QrZoomDialog
import uniffi.graffito_shell.ActivityAction
import uniffi.graffito_shell.HomeAction
import uniffi.graffito_shell.ModalsAction
import uniffi.graffito_shell.NbkReceivedSatsView
import uniffi.graffito_shell.NoteAction
import uniffi.graffito_shell.NotebooksAction
import com.byteapps.graffito.ui.screens.AccountPickerScreen
import com.byteapps.graffito.ui.screens.BackupWordsScreen
import com.byteapps.graffito.ui.screens.DiceClearConfirmDialog
import com.byteapps.graffito.ui.screens.DiceScreen
import com.byteapps.graffito.ui.screens.EntropySourceScreen
import com.byteapps.graffito.ui.screens.ImportKeyScreen
import com.byteapps.graffito.ui.screens.InfoScreen
import com.byteapps.graffito.ui.screens.OnboardingScreen
import com.byteapps.graffito.ui.screens.PlaceholderScreen
import com.byteapps.graffito.ui.screens.FundingWalletsScreen
import com.byteapps.graffito.ui.screens.FundingWalletScreen
import com.byteapps.graffito.ui.screens.ExportPsbtScreen
import com.byteapps.graffito.ui.screens.ImportSignedPsbtScreen
import com.byteapps.graffito.ui.screens.FundRenameDialog
import com.byteapps.graffito.ui.screens.QuizScreen
import com.byteapps.graffito.ui.screens.TermsScreen
import com.byteapps.graffito.ui.screens.WelcomeCallbacks
import com.byteapps.graffito.ui.screens.nbk.NBK_ROUTES
import com.byteapps.graffito.ui.screens.nbk.NbkListPlace
import com.byteapps.graffito.ui.screens.nbk.hidesNotePage
import com.byteapps.graffito.ui.screens.nbk.NbkCardViews
import com.byteapps.graffito.ui.screens.nbk.NbkScreens
import com.byteapps.graffito.ui.screens.whyCoinsCannotPay
import uniffi.graffito_ffi.ViewSection
import kotlinx.coroutines.delay
import uniffi.graffito_ffi.GraffitoApp
import uniffi.graffito_shell.AccountPickerAction
import uniffi.graffito_shell.AccountPickerView
import uniffi.graffito_shell.Action
import uniffi.graffito_shell.BackupWordsAction
import uniffi.graffito_shell.BackupWordsView
import uniffi.graffito_shell.DiceAction
import uniffi.graffito_shell.DiceView
import uniffi.graffito_shell.EntropySourceAction
import uniffi.graffito_shell.EntropySourceView
import uniffi.graffito_shell.ImportKeyAction
import uniffi.graffito_shell.ImportKeyView
import uniffi.graffito_shell.InfoView
import uniffi.graffito_shell.HomeView
import uniffi.graffito_shell.NoteView
import uniffi.graffito_shell.ActivityView
import uniffi.graffito_shell.NbkAddBitcoinView
import uniffi.graffito_shell.NbkBitcoinView
import uniffi.graffito_shell.NbkCloseView
import uniffi.graffito_shell.NbkAddContactView
import uniffi.graffito_shell.NbkCardSettingsView
import uniffi.graffito_shell.NbkCompareView
import uniffi.graffito_shell.NbkContactView
import uniffi.graffito_shell.NbkOwnCardView
import uniffi.graffito_shell.NbkRecordCardView
import uniffi.graffito_shell.NbkStepReviewView
import uniffi.graffito_shell.NbkContactsView
import uniffi.graffito_shell.NbkFasterView
import uniffi.graffito_shell.NbkListView
import uniffi.graffito_shell.NbkNoteView
import uniffi.graffito_shell.NbkReviewView
import uniffi.graffito_shell.NbkSentView
import uniffi.graffito_shell.NbkView
import uniffi.graffito_shell.NbkWriteView
import uniffi.graffito_shell.NotebooksView
import uniffi.graffito_shell.PublicKeysView
import uniffi.graffito_shell.PrivateKeysView
import uniffi.graffito_shell.PrivateKeysAction
import uniffi.graffito_shell.QuantumKeysView
import uniffi.graffito_shell.ModalsView
import uniffi.graffito_shell.SettingsView
import uniffi.graffito_shell.ComposeView
import uniffi.graffito_shell.ChangeView
import uniffi.graffito_shell.PayFromView
import uniffi.graffito_shell.ConfirmView
import uniffi.graffito_shell.ExportPsbtView
import uniffi.graffito_shell.FundingWalletScreenView
import uniffi.graffito_shell.ConfirmAction
import uniffi.graffito_shell.CoinsAction
import uniffi.graffito_shell.CoinsView
import uniffi.graffito_shell.SweepView
import uniffi.graffito_shell.SettingsAction
import uniffi.graffito_shell.Modal
import uniffi.graffito_shell.OnboardingAction
import uniffi.graffito_shell.OnboardingView
import uniffi.graffito_shell.QuizAction
import uniffi.graffito_shell.QuizView
import uniffi.graffito_shell.Route
import uniffi.graffito_shell.TermsAction
import uniffi.graffito_shell.TermsView
import uniffi.graffito_shell.UiAction
import uniffi.graffito_shell.UiView
import uniffi.graffito_shell.ViewInput

/** Every view the screens read, as value types (what [GraffitoContent] renders). */
data class ScreenViews(
    val ui: UiView,
    val modals: List<Modal>,
    val info: InfoView,
    val terms: TermsView,
    val onboarding: OnboardingView,
    val entropySource: EntropySourceView,
    val dice: DiceView,
    val backupWords: BackupWordsView,
    val quiz: QuizView,
    val importKey: ImportKeyView,
    val accountPicker: AccountPickerView,
    val home: HomeView,
    val note: NoteView,
    val activity: ActivityView,
    val notebooks: NotebooksView,
    val publicKeys: PublicKeysView,
    val modalsView: ModalsView,
    val settings: SettingsView,
    val compose: ComposeView,
    val change: ChangeView,
    val payFrom: PayFromView,
    val confirm: ConfirmView,
    val coins: CoinsView,
    val sweep: SweepView,
    val exportPsbt: ExportPsbtView,
    val fundingWalletScreen: FundingWalletScreenView,
    val privateKeys: PrivateKeysView,
    val quantumKeys: QuantumKeysView,
    /** The new notebooks: the list, the open one, "Add bitcoin". The shell keeps them empty while they are off. */
    val nbkList: NbkListView,
    val nbk: NbkView,
    val nbkAddBitcoin: NbkAddBitcoinView,
    /** Writing a note, its review, what became of it, a higher fee; and the contacts, whom a note can be written to. */
    val nbkWrite: NbkWriteView,
    val nbkReview: NbkReviewView,
    val nbkSent: NbkSentView,
    val nbkFaster: NbkFasterView,
    val nbkContacts: NbkContactsView,
    /** The own contact card, its record and what is reviewed of it, its settings; a card that came in, one contact, their check words. */
    val nbkOwnCard: NbkOwnCardView,
    val nbkRecordCard: NbkRecordCardView,
    val nbkCardSettings: NbkCardSettingsView,
    val nbkStepReview: NbkStepReviewView,
    val nbkAddContact: NbkAddContactView,
    val nbkContact: NbkContactView,
    val nbkCompare: NbkCompareView,
    val nbkReceivedSats: NbkReceivedSatsView,
    /** Closing a notebook, and the bitcoin of all of them. */
    val nbkClose: NbkCloseView,
    val nbkBitcoin: NbkBitcoinView,
    /** One note of a new notebook. Empty while its page is not shown. */
    val nbkNotePage: NbkNoteView,
    /** Per section: how many inputs the shell had processed when that section's view was read (Contract 5, "Input sequence"). */
    val applied: Map<uniffi.graffito_ffi.ViewSection, Long> = emptyMap(),
    /** Per section: how many published snapshots re-read it. A screen's action guard watches this (see [rememberActionGuard]). */
    val changes: Map<uniffi.graffito_ffi.ViewSection, Long> = emptyMap(),
) {
    /**
     * These views after the UI wrote [input] to the shell. The shell does not
     * echo a UI write, so a model keeps its own copy of the field current.
     */
    fun withInput(input: ViewInput): ScreenViews = when (input) {
        is ViewInput.AdvancedExpanded -> copy(backupWords = backupWords.copy(advancedExpanded = input.v1))
        is ViewInput.EntropySalt -> copy(backupWords = backupWords.copy(entropySalt = input.v1))
        is ViewInput.QuizAnswer -> copy(quiz = quiz.copy(quizAnswer = input.v1))
        is ViewInput.ImportText -> copy(importKey = importKey.copy(importText = input.v1))
        is ViewInput.NbCreateName -> copy(accountPicker = accountPicker.copy(nbCreateName = input.v1))
        is ViewInput.ShowArchived -> copy(notebooks = notebooks.copy(showArchived = input.v1))
        is ViewInput.FilterExpanded -> copy(home = home.copy(filterExpanded = input.v1))
        is ViewInput.NoteUnlockPassphrase -> copy(note = note.copy(noteUnlockPassphrase = input.v1))
        is ViewInput.NbRenameInput -> copy(modalsView = modalsView.copy(nbRenameInput = input.v1))
        is ViewInput.BumpRate -> copy(modalsView = modalsView.copy(bumpRate = input.v1))
        is ViewInput.RenameInput -> copy(modalsView = modalsView.copy(renameInput = input.v1))
        is ViewInput.RenamePqInput -> copy(modalsView = modalsView.copy(renamePqInput = input.v1))
        is ViewInput.ContactInput -> copy(ui = ui.copy(contactInput = input.v1))
        is ViewInput.NodeIndex -> copy(ui = ui.copy(nodeIndex = input.v1))
        is ViewInput.NodeAddressText -> copy(ui = ui.copy(nodeAddressText = input.v1))
        is ViewInput.NodeCoreUser -> copy(settings = settings.copy(nodeCoreUser = input.v1))
        is ViewInput.NodeCorePass -> copy(settings = settings.copy(nodeCorePass = input.v1))
        is ViewInput.NodeCoreSaveCreds -> copy(settings = settings.copy(nodeCoreSaveCreds = input.v1))
        is ViewInput.NodeCustomText -> copy(settings = settings.copy(nodeCustomText = input.v1))
        is ViewInput.ExplorerIndex -> copy(settings = settings.copy(explorerIndex = input.v1))
        is ViewInput.ExplorerCustomText -> copy(settings = settings.copy(explorerCustomText = input.v1))
        is ViewInput.ChunkText -> copy(settings = settings.copy(chunkText = input.v1))
        is ViewInput.ChunkCustom -> copy(settings = settings.copy(chunkCustom = input.v1))
        is ViewInput.LocktimeMode -> copy(settings = settings.copy(locktimeMode = input.v1))
        is ViewInput.LocktimeText -> copy(settings = settings.copy(locktimeText = input.v1))
        is ViewInput.ComposeDefaultVisibility -> copy(settings = settings.copy(composeDefaultVisibility = input.v1))
        is ViewInput.ComposeDefaultFeeTier -> copy(settings = settings.copy(composeDefaultFeeTier = input.v1))
        is ViewInput.ComposeDefaultFeeRate -> copy(settings = settings.copy(composeDefaultFeeRate = input.v1))
        is ViewInput.ComposeDefaultGift -> copy(settings = settings.copy(composeDefaultGift = input.v1))
        is ViewInput.ComposeDefaultPayfrom -> copy(settings = settings.copy(composeDefaultPayfrom = input.v1))
        is ViewInput.ComposeDefaultCoins -> copy(settings = settings.copy(composeDefaultCoins = input.v1))
        is ViewInput.ComposeDefaultPqMlkem -> copy(settings = settings.copy(composeDefaultPqMlkem = input.v1))
        is ViewInput.ComposeText -> copy(compose = compose.copy(composeText = input.v1))
        is ViewInput.RateText -> copy(compose = compose.copy(rateText = input.v1))
        is ViewInput.GiftSats -> copy(compose = compose.copy(giftSats = input.v1))
        is ViewInput.PqPassphraseText -> copy(compose = compose.copy(pqPassphraseText = input.v1))
        is ViewInput.SheetKind -> copy(compose = compose.copy(sheetKind = input.v1))
        is ViewInput.CardOpen -> copy(compose = compose.copy(cardOpen = input.v1))
        is ViewInput.PromoteDefault -> copy(compose = compose.copy(promoteDefault = input.v1))
        is ViewInput.ChangeAddress -> copy(ui = ui.copy(changeAddress = input.v1))
        is ViewInput.SweepRateText -> copy(sweep = sweep.copy(sweepRateText = input.v1))
        is ViewInput.SweepInputsExpanded -> copy(sweep = sweep.copy(sweepInputsExpanded = input.v1))
        is ViewInput.SweepFundExternal -> copy(sweep = sweep.copy(sweepFundExternal = input.v1))
        is ViewInput.SweepLocktimeHeight -> copy(sweep = sweep.copy(sweepLocktimeHeight = input.v1))
        is ViewInput.SweepLocktimeExpanded -> copy(sweep = sweep.copy(sweepLocktimeExpanded = input.v1))
        is ViewInput.FundingDescriptor -> copy(fundingWalletScreen = fundingWalletScreen.copy(fundingDescriptor = input.v1))
        is ViewInput.FundRenameInput -> copy(modalsView = modalsView.copy(fundRenameInput = input.v1))
        is ViewInput.RevealShowSeedqr -> copy(privateKeys = privateKeys.copy(revealShowSeedqr = input.v1))
        is ViewInput.PqGenExtra -> copy(quantumKeys = quantumKeys.copy(pqGenExtra = input.v1))
        is ViewInput.PqImportText -> copy(quantumKeys = quantumKeys.copy(pqImportText = input.v1))
        else -> this
    }

    companion object {
        /** A snapshot of an app's current views (tests and previews). */
        fun of(app: GraffitoApp): ScreenViews {
            val applied = app.inputsApplied().toLong() // first, then the getters
            return ScreenViews(
                app.ui(), app.openModals(), app.info(), app.terms(), app.onboarding(), app.entropySource(),
                app.dice(), app.backupWords(), app.quiz(), app.importKey(), app.accountPicker(),
                app.home(), app.note(), app.activity(), app.notebooks(), app.publicKeys(), app.modals(), app.settings(),
                app.compose(), app.change(), app.payFrom(), app.confirm(), app.coins(), app.sweep(), app.exportPsbt(), app.fundingWalletScreen(), app.privateKeys(), app.quantumKeys(),
                app.nbkList(), app.nbk(), app.nbkAddBitcoin(),
                app.nbkWrite(), app.nbkReview(), app.nbkSent(), app.nbkFaster(), app.nbkContacts(),
                app.nbkOwnCard(), app.nbkRecordCard(), app.nbkCardSettings(), app.nbkStepReview(), app.nbkAddContact(), app.nbkContact(), app.nbkCompare(), app.nbkReceivedSats(), app.nbkClose(), app.nbkBitcoin(), app.nbkNotePage(),
                applied = uniffi.graffito_ffi.ViewSection.values().associateWith { applied },
            )
        }
    }
}

/**
 * Routes that show key material (recovery words, the roll fingerprint and last rolls, private keys,
 * the quantum keys screen with its secret import and extra-entropy fields, the import and quiz
 * fields), and the pages that take a contact card and the address for the bitcoin of a closed notebook, into which a phrase can be pasted by mistake: capture-proof, and so are the dialogs shown over them.
 */
val SECURE_ROUTES = setOf(Route.BACKUP_WORDS, Route.PRIVATE_KEYS, Route.QUANTUM_KEYS, Route.IMPORT_KEY, Route.QUIZ, Route.DICE, Route.EXPORT_PSBT, Route.IMPORT_SIGNED_PSBT, Route.NBK_ADD_CONTACT, Route.NBK_CLOSE)

/**
 * [SECURE_ROUTES], plus the note screen while the open note is private (its text is the secret), a private draft in
 * compose, a confirm screen that shows a note, and the pages of the new notebooks that show the text of a private note: the
 * open notebook, writing, the review, the review of a step, and one note, that one also while a password can be typed on it.
 */
fun isSecureRoute(route: Route, notePrivate: Boolean, composePrivate: Boolean = false, confirmShowsNote: Boolean = false, nbkPrivate: Boolean = false, nbkWritePrivate: Boolean = false, nbkReviewPrivate: Boolean = false, nbkStepReviewPrivate: Boolean = false, nbkNoteHidden: Boolean = false): Boolean =
    route in SECURE_ROUTES || (route == Route.NOTE && notePrivate) ||
        // Writing a private note: the draft is the secret. Confirm shows the note text it is about to publish.
        (route == Route.COMPOSE && composePrivate) || (route == Route.CONFIRM && confirmShowsNote) ||
        (route == Route.NBK_NOTEBOOK && nbkPrivate) || (route == Route.NBK_WRITE && nbkWritePrivate) || (route == Route.NBK_REVIEW && nbkReviewPrivate) ||
        (route == Route.NBK_STEP_REVIEW && nbkStepReviewPrivate) || (route == Route.NBK_NOTE_PAGE && nbkNoteHidden)

/** [isSecureRoute] for what [views] show on [route]. Both the shell's flag and the hold on the window ask here. */
fun isSecureRoute(route: Route, views: ScreenViews): Boolean =
    isSecureRoute(route, views.note.noteIsPrivate, views.compose.composePrivate, views.confirm.confirmNote.isNotEmpty(), views.nbk.showsPrivateText, views.nbkWrite.showsPrivateText, views.nbkReview.showsPrivateText, views.nbkStepReview.review.showsPrivateText, hidesNotePage(views.nbkNotePage))

/**
 * The last rolls for the dice screen: the tail of the rolls tapped on this screen while the list
 * still matches the shell's count, a dash per roll the screen did not see (a kept sequence).
 */
fun recentRolls(rolls: List<Int>, count: Int, shown: Int = 6): String = when {
    count <= 0 -> ""
    rolls.size == count -> rolls.takeLast(shown).joinToString(" ")
    else -> "–"
}

/**
 * The shell owns navigation: this renders `ui.screen` and sends actions back.
 * There is no back stack here. System and predictive back become the shell's
 * `NavBack`; what that does (close an overlay, go up a level, refuse at a
 * root) is the shell's `back_step`.
 */
@Composable
fun GraffitoRoot(model: AppViewModel) {
    val ready by model.ready.collectAsStateWithLifecycle()
    val failure by model.failure.collectAsStateWithLifecycle()
    val views by model.views.collectAsStateWithLifecycle()
    val canAskToUnlock by model.canAskToUnlock.collectAsStateWithLifecycle()
    val lockCheckUp by model.host.checking.collectAsStateWithLifecycle()
    when {
        failure != null -> FailedScreen(failure!!, onRestart = model::restart)
        !ready || views == null -> StartingScreen()
        else -> GraffitoContent(
            views!!,
            secureWindow = model.host.secureWindow,
            dispatch = model::dispatch,
            input = model::input,
            reread = model::reread,
            newScanSession = model::scanSession,
            // The app-wide "Block screenshots" setting; a test-hooks build may force it (StartOptions.blockScreenshots).
            blockScreenshots = model.blockScreenshotsOverride ?: views!!.settings.blockScreenshots,
            canAskToUnlock = canAskToUnlock,
            lockCheckUp = lockCheckUp,
            // A real app routes the flag through the shell (UiAction::SecureScreenChanged
            // reaches PlatformHost.set_secure_screen); a fixture app has no host call.
            onSecureScreen = { on ->
                if (model.isReal) model.dispatch(Action.Ui(UiAction.SecureScreenChanged(on))) else model.host.setSecureScreen(on)
            },
        )
    }
}

/** Shown while the real app is being created off the main thread. */
@Composable
private fun StartingScreen() {
    Surface(Modifier.fillMaxSize()) {
        Box(Modifier.fillMaxSize(), contentAlignment = Alignment.Center) { CircularProgressIndicator() }
    }
}

/** The visible error state: the app failed to start or its shell thread died. */
@Composable
private fun FailedScreen(message: String, onRestart: () -> Unit) {
    Surface(Modifier.fillMaxSize()) {
        Column(
            Modifier.safeDrawingPadding().padding(horizontal = screenMargin(), vertical = 24.dp), verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text("Something went wrong", style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
            Text(message, style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center)
            Text("Your notes and key are stored safely and are not affected.", style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
            MainButton(onClick = onRestart, modifier = Modifier.padding(top = 8.dp)) { Text("Restart") }
        }
    }
}

/**
 * The stateless body of [GraffitoRoot]: value-type views in, actions and
 * UI-written inputs out. Tests and previews can drive it with hand-made views
 * and a recording `dispatch`.
 */
@Composable
fun GraffitoContent(
    views: ScreenViews,
    dispatch: (Action) -> Unit,
    input: (ViewInput) -> Long = { 0L },
    /** Re-read one section's view (acknowledges the shell's writes to it, Contract 5). */
    reread: (ViewSection) -> Unit = {},
    onSecureScreen: (Boolean) -> Unit = {},
    secureWindow: SecureWindow? = null,
    /** Makes the QR scan session for the scan that is open now (the camera feeds it); null in tests that never open the camera. */
    newScanSession: () -> uniffi.graffito_ffi.ScanSession? = { null },
    /**
     * The app-wide "Block screenshots" setting (Settings; with no saved choice on in a release build, off in a debug / test build). The ONE input every capture
     * decision below reads: the window flag ([SecureWindow.setBlocking]), the shell's secure-screen call and
     * every dialog and sheet policy ([OverlaySecurity.policy]). Off: nothing is hidden from capture.
     */
    blockScreenshots: Boolean = views.settings.blockScreenshots,
    /** What the shell was last told ([AppViewModel.canAskToUnlock]); Settings shows "Ask to unlock" only then. */
    canAskToUnlock: Boolean = false,
    /** A screen lock check is up ([com.byteapps.graffito.AndroidPlatformHost.checking]). */
    lockCheckUp: Boolean = false,
    /** Opens the phone's screen lock setting, false when it has none; a test counts the taps instead. */
    openScreenLock: (android.content.Context) -> Boolean = ::openScreenLockSetting,
) {
    val ui = views.ui
    val modals = views.modals
    val route = ui.screen

    // Roots the shell refuses back on (both notebook lists, onboarding, the
    // first-run terms gate): leave back to the system (exit the app) unless
    // an overlay is open, which back closes.
    val shellHandlesBack = modals.isNotEmpty() || !(
        route == Route.NOTEBOOKS || route == Route.NBK_LIST || route == Route.ONBOARDING ||
            (route == Route.TERMS && ui.termsAcceptMode)
        )
    // A field of Settings commits when it loses the focus, so a way out takes the focus first, as a row there does
    // (SettingsRow): left to the screen going away, the edit was sent after the tap that left.
    val focus = androidx.compose.ui.platform.LocalFocusManager.current
    val leave = { a: Action -> if (route == Route.SETTINGS) focus.clearFocus(); dispatch(a) }
    BackHandler(enabled = shellHandlesBack) { leave(Action.Ui(UiAction.NavBack)) }

    // Screens that show key material are capture-proof (the Slint app's list) while "Block screenshots" is on.
    // A private note's detail is capture-proof too (plan decision 10): the Slint list plus the note text.
    val secure = isSecureRoute(route, views) || Modal.PQ_IMPORTED_PRIVATE in modals ||
        (Modal.SCANNING in modals && views.modalsView.scanSecure)
    // What the shell is told is already gated by the setting (the window gates it again in SecureWindow).
    val blocked = blocksCapture(blockScreenshots, secure)
    LaunchedEffect(blocked) { onSecureScreen(blocked) }
    // The window flag itself does not wait for the shell: the UI holds it while any secure
    // content is composed (see SecureWindow). Without a host-owned one (tests, previews) the
    // content binds its own to the activity's window.
    val ownSecure = remember { SecureWindow() }
    val sw = secureWindow ?: ownSecure
    if (secureWindow == null) {
        val activity = androidx.compose.ui.platform.LocalContext.current.findActivity()
        androidx.compose.runtime.DisposableEffect(activity) { sw.bind(activity?.window); onDispose { sw.bind(null) } }
    }
    // The setting reaches the window in the same apply phase as the holders below, before the frame draws.
    androidx.compose.runtime.SideEffect { sw.setBlocking(blockScreenshots) }
    if (Modal.PQ_IMPORTED_PRIVATE in modals || (Modal.SCANNING in modals && views.modalsView.scanSecure)) HoldSecure(sw)

    // The shell's toast (copy confirmations), and a local notice for what this
    // build cannot do yet.
    var notice by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(notice) { if (notice != null) { delay(3000); notice = null } }
    val message = notice ?: ui.toastText.takeIf { ui.toastOpen && !isNoLockToast(ui) }
    // Which public-key row's QR was tapped (the shell's zoom flag does not say). Not secret.
    var zoomedKey by remember { mutableStateOf<String?>(null) }

    // "Note published" once per `HomeView.published_seq` bump: the shell raises it when a publish is
    // accepted (never on a failed broadcast, a rebroadcast or a repaint). The first value seeds
    // what was last shown, so a revisit or a restart says nothing.
    val snackbars = remember { SnackbarHostState() }
    val publishedSeq = views.home.publishedSeq
    var shownSeq by remember { mutableStateOf(publishedSeq) }
    LaunchedEffect(publishedSeq) {
        if (publishedSeq > shownSeq) {
            shownSeq = publishedSeq
            snackbars.showSnackbar("Note published.", duration = SnackbarDuration.Short)
        }
    }

    val context = androidx.compose.ui.platform.LocalContext.current
    val share: (String) -> Unit = { text ->
        // Platform share sheet; user-initiated, the text is never logged.
        try {
            context.startActivity(
                android.content.Intent.createChooser(
                    android.content.Intent(android.content.Intent.ACTION_SEND).setType("text/plain").putExtra(android.content.Intent.EXTRA_TEXT, text), null,
                ),
            )
        } catch (e: Exception) { notice = "Sharing is not available on this device." }
    }
    val setScreenLock = { if (!openScreenLock(context)) notice = "Set a screen lock in your phone's settings." }
    // Pulling to refresh while a sync runs says so (the Slint sync button's busy tap) instead of starting another.
    val refresh = { dispatch(Action.Ui(if (ui.netBusy) UiAction.SyncBusyToast else UiAction.Refresh)) }
    val refreshNotebooks = { dispatch(Action.Ui(if (ui.netBusy) UiAction.SyncBusyToast else UiAction.RefreshNotebooks)) }

    val tab = Tab.of(route)
    // Above the pages: each is gone once it has faded out. Three numbers, so they may be saved.
    val nbkPlace = androidx.compose.runtime.saveable.rememberSaveable(saver = NbkListPlace.Saver) { NbkListPlace() }
    // Compose asked for the last section of Pay from; over once that is shown. Not where the app is: the route says that.
    // Opening may come to nothing (a cancelled unlock), so any other action on Compose, or another route, ends it too.
    var payFromAtChange by remember { mutableStateOf(false) }
    LaunchedEffect(route) { if (route != Route.PAY_FROM) payFromAtChange = false }
    // The shell exposes no list of rolls (contract request), so the screen keeps the ones tapped here.
    val rolls = remember { androidx.compose.runtime.mutableStateListOf<Int>() }
    val latest = androidx.compose.runtime.rememberUpdatedState(views)
    LaunchedEffect(ui.diceCount) { if (ui.diceCount == 0) rolls.clear() }
    // A keyboard never travels to another screen: a dialog's keyboard (the randomness text) used to stay up over the
    // recovery phrase and took the next back press to close itself.
    val keyboard = androidx.compose.ui.platform.LocalSoftwareKeyboardController.current
    // Saved, because a rotation starts this effect again on the same screen, and must not take the keyboard from someone typing.
    var keyboardRoute by androidx.compose.runtime.saveable.rememberSaveable { mutableStateOf<String?>(null) }
    LaunchedEffect(route) {
        if (keyboardRoute != route.name) {
            keyboardRoute = route.name
            keyboard?.hide()
        }
    }
    androidx.compose.runtime.CompositionLocalProvider(
        LocalScreenSnackbars provides snackbars,
        LocalInputApplied provides { section -> views.applied[section] ?: 0L },
        LocalSectionChanges provides { section -> views.changes[section] ?: 0L },
        LocalUiStatus provides ui.status,
        LocalOverlaySecurity provides OverlaySecurity(
            overSecureScreen = secure,
            windowsBound = secureWindow == null || secureWindow.isBound(),
            blockScreenshots = blockScreenshots,
        ),
    ) {
    Scaffold(
        modifier = Modifier.semantics { testTagsAsResourceId = true },
        contentWindowInsets = WindowInsets(0),
        bottomBar = { if (tab != null) GraffitoNavigationBar(tab, newNotebooks = views.nbkList.offered, leave) },
        snackbarHost = {
            Column {
                GoogleBackupSnackbar(ui, setScreenLock)
                if (message != null) {
                    Snackbar(Modifier.padding(16.dp).testTag(Ids.MODAL_TOAST)) { Text(message, Modifier.testTag(Ids.MODAL_TOAST_TEXT)) }
                }
            }
        },
    ) { inner ->
        AnimatedContent(
            targetState = route,
            modifier = Modifier.padding(inner).consumeWindowInsets(inner),
            transitionSpec = { fadeIn() togetherWith fadeOut() },
            label = "route",
        ) { r ->
            val back = { leave(Action.Ui(UiAction.NavBack)) }
            // The outgoing screen stays composed through the exit transition, so it keeps the flag.
            if (isSecureRoute(r, views)) HoldSecure(sw)
            when (r) {
                Route.INFO -> InfoScreen(views.info, onBack = back)
                Route.TERMS -> {
                    TermsScreen(
                        views.terms,
                        acceptMode = ui.termsAcceptMode,
                        onAccept = { dispatch(Action.Terms(TermsAction.ACCEPT_TERMS)) },
                        onBack = back,
                    )
                }
                Route.ONBOARDING -> OnboardingScreen(
                    views.onboarding, ui.status,
                    WelcomeCallbacks(
                        onContinueSaved = { dispatch(Action.Onboarding(OnboardingAction.RestoreSavedKey)) },
                        onImport = { dispatch(Action.Onboarding(OnboardingAction.DoorImport)) },
                        // Each create path is ONE action: the entropy-source screen is never visited.
                        onCreateDevice = { dispatch(Action.Onboarding(OnboardingAction.DoorCreateDevice(it))) },
                        onCreateDice = { dispatch(Action.Onboarding(OnboardingAction.DoorCreateDice(it))) },
                        onCreateWithSalt = { dispatch(Action.Onboarding(OnboardingAction.DoorCreateWithSalt(it))) },
                        onCreateDiceMixed = { dispatch(Action.Onboarding(OnboardingAction.DoorCreateDiceMixed)) },
                        onOpenRandomness = { reread(ViewSection.BACKUP_WORDS) },
                        onAcknowledgeReplace = { dispatch(Action.Onboarding(OnboardingAction.CreateAcknowledgeReplace)) },
                        onSetScreenLock = setScreenLock,
                    ),
                    salt = rememberShellField(views.backupWords.entropySalt.reveal(), ViewSection.BACKUP_WORDS) { input(ViewInput.EntropySalt(RedactedSecret(it))) },
                )
                Route.ENTROPY_SOURCE -> EntropySourceScreen(
                    views.entropySource, ui.newWordCount,
                    onPick = { dispatch(Action.EntropySource(EntropySourceAction.PickEntropySource(it))) },
                    onBack = back,
                )
                Route.DICE -> DiceScreen(
                    views.dice, ui.diceCount, ui.newWordCount, ui.diceHash,
                    recentRolls = recentRolls(rolls, ui.diceCount),
                    onRoll = { rolls.add(it); dispatch(Action.Ui(UiAction.DiceRoll(it))) },
                    onUndo = { rolls.removeLastOrNull(); dispatch(Action.Dice(DiceAction.DICE_UNDO)) },
                    onStartOver = {
                        // The roll count at the moment of the tap, not the one this composition was made with.
                        val now = latest.value.ui.diceCount
                        if (now <= 5) rolls.clear()
                        dispatch(Action.Ui(if (now > 5) UiAction.OpenDiceClearConfirm else UiAction.DiceClear))
                    },
                    onContinue = { dispatch(Action.Dice(DiceAction.DICE_CONTINUE)) },
                    onBack = back,
                    onDiceOnly = { dispatch(Action.Dice(if (it) DiceAction.DICE_USE_ONLY else DiceAction.DICE_USE_MIXED)) },
                    status = ui.status,
                )
                Route.BACKUP_WORDS -> BackupWordsScreen(
                    views.backupWords, ui.backupWordList.reveal(),
                    onContinue = { dispatch(Action.BackupWords(BackupWordsAction.BACKUP_CONTINUE)) },
                    onBack = back,
                    backup = { GoogleBackupCard(ui, dispatch) },
                )
                Route.QUIZ -> QuizScreen(
                    views.quiz, ui.status,
                    onAnswer = { input(ViewInput.QuizAnswer(RedactedSecret(it))) },
                    onSubmit = { dispatch(Action.Quiz(QuizAction.QuizSubmit(RedactedSecret(it)))) },
                    onBack = back,
                )
                Route.IMPORT_KEY -> ImportKeyScreen(
                    views.importKey, ui.importQuestion, ui.importQuestionTitle, ui.importQuestionText, lockCheckUp,
                    onText = {
                        // The field's text, then the live-detection action, in order.
                        val n = input(ViewInput.ImportText(RedactedSecret(it)))
                        dispatch(Action.ImportKey(ImportKeyAction.ImportChanged(RedactedSecret(it))))
                        n
                    },
                    onLeft = { dispatch(Action.ImportKey(ImportKeyAction.ImportFieldLeft)) },
                    onPaste = { dispatch(Action.ImportKey(ImportKeyAction.PasteImport)) },
                    // Opens the capture-proof scanner; Rust decodes the key and puts it in the field like a paste.
                    onScan = { dispatch(Action.ImportKey(ImportKeyAction.ImportScan)) },
                    onFile = { dispatch(Action.ImportKey(ImportKeyAction.ImportFile)) },
                    onAccept = { dispatch(Action.Ui(UiAction.ImportQuestionAccept(it))) },
                    onCancel = { dispatch(Action.Ui(UiAction.ImportQuestionCancel)) },
                    onConfirm = { dispatch(Action.ImportKey(ImportKeyAction.ImportConfirm(RedactedSecret(it)))) },
                    onBack = back,
                    backup = { GoogleBackupCard(ui, dispatch) },
                )
                Route.ACCOUNT_PICKER -> AccountPickerScreen(
                    views.accountPicker,
                    onName = { input(ViewInput.NbCreateName(it)) },
                    onPick = { dispatch(Action.AccountPicker(AccountPickerAction.PickAccount(it))) },
                    onShowMore = { dispatch(Action.AccountPicker(AccountPickerAction.ShowMoreAccounts)) },
                    onBack = back,
                )
                Route.NOTEBOOKS -> NotebooksScreen(
                    ui, views.notebooks,
                    onOpen = { dispatch(Action.Notebooks(NotebooksAction.OpenNotebook(it))) },
                    onRename = { i, name -> dispatch(Action.Notebooks(NotebooksAction.NbRenameStart(i, name))) },
                    onArchive = { i, archive -> dispatch(Action.Notebooks(NotebooksAction.NbArchive(i, archive))) },
                    onCreate = { dispatch(Action.Notebooks(NotebooksAction.CreateNotebook)) },
                    onShowArchived = { input(ViewInput.ShowArchived(it)) },
                    onRefresh = refreshNotebooks,
                )
                Route.HOME -> HomeScreen(
                    ui, views.home,
                    onOpenNote = { dispatch(Action.Home(HomeAction.OpenNote(it))) },
                    onOpenWeb = { dispatch(Action.Home(HomeAction.OpenNoteWebUrl(it))) },
                    onToggleSender = { key, excluded -> dispatch(Action.Home(HomeAction.ToggleSender(key, excluded))) },
                    onShowOnly = { dispatch(Action.Home(HomeAction.ShowOnlySenders(it))) },
                    onFilterOpen = { input(ViewInput.FilterExpanded(it)) },
                    onCompose = { dispatch(Action.Home(HomeAction.ComposeOpen)) },
                    onLoadMore = { dispatch(Action.Ui(UiAction.NotesLoadMore)) },
                    onRefresh = refresh,
                    onCopyAddress = { dispatch(Action.Ui(UiAction.CopyText("address", RedactedSecret(ui.address)))) },
                    onShareAddress = share,
                    onBack = back,
                )
                Route.NOTE -> NoteScreen(
                    ui, views.note, views.home.notebookTitle,
                    NoteCallbacks(
                        onReply = { dispatch(Action.Note(NoteAction.REPLY_TO_NOTE)) },
                        onReplyAll = { dispatch(Action.Note(NoteAction.REPLY_ALL_TO_NOTE)) },
                        onCopyText = { dispatch(Action.Ui(UiAction.CopyText("note-text", RedactedSecret(it)))) },
                        onCopyTxid = { dispatch(Action.Ui(UiAction.CopyText("txid", RedactedSecret(it)))) },
                        onShare = share,
                        onOpenWeb = { dispatch(Action.Note(NoteAction.OPEN_NOTE_WEB)) },
                        onRebroadcast = { dispatch(Action.Ui(UiAction.ActRetry(ui.noteViewId, true))) },
                        onSpeedUp = { dispatch(Action.Activity(ActivityAction.ActBumpOpen(ui.noteViewId, true))) },
                        onPassphrase = { input(ViewInput.NoteUnlockPassphrase(RedactedSecret(it))) },
                        onUnlock = { dispatch(Action.Note(NoteAction.UNLOCK_NOTE)) },
                        onBack = back,
                    ),
                )
                Route.ACTIVITY -> ActivityScreen(
                    ui, views.activity,
                    ActivityCallbacks(
                        onSpeedUp = { ref, isNote -> dispatch(Action.Activity(ActivityAction.ActBumpOpen(ref, isNote))) },
                        onRebroadcast = { ref, isNote -> dispatch(Action.Ui(UiAction.ActRetry(ref, isNote))) },
                        onExplorer = { dispatch(Action.Ui(UiAction.ActExplorer(it))) },
                        onCopyTxid = { dispatch(Action.Ui(UiAction.CopyValue(it))) },
                        onRefresh = refreshNotebooks,
                        onBack = back,
                    ),
                )
                Route.PUBLIC_KEYS -> PublicKeysScreen(
                    ui, views.publicKeys,
                    onCopy = { dispatch(Action.Ui(UiAction.CopyValue(it))) },
                    onShare = share,
                    onZoom = { label -> zoomedKey = label; input(ViewInput.QrZoomOpen(true)) },
                    onBack = back,
                )
                Route.SETTINGS -> SettingsScreen(ui, views.settings, dispatch, input, onBack = back, canAskToUnlock = canAskToUnlock, onSetScreenLock = setScreenLock)
                Route.CONTACTS -> ContactsScreen(
                    ui,
                    ContactsCallbacks(
                        onPick = { dispatch(Action.Contacts(ContactsAction.PickContact(it))) },
                        onAddress = { input(ViewInput.ContactInput(it)) },
                        onRename = { a, n, synced -> dispatch(Action.Ui(UiAction.StartRename(a, n, synced))) },
                        onRemove = { a, n -> dispatch(Action.Contacts(ContactsAction.ConfirmRemove(a, n))) },
                        onScan = { dispatch(Action.Contacts(ContactsAction.ContactScan)) },
                        onBack = back,
                    ),
                )
                Route.COMPOSE -> ComposeScreen(ui, views.compose, views.change, { payFromAtChange = false; dispatch(it) }, input, onOpenChange = { payFromAtChange = true; dispatch(Action.Compose(ComposeAction.OpenFundingScreen)) }, onBack = back)
                Route.CONFIRM -> ConfirmScreen(ui, views.confirm, onBroadcast = { dispatch(Action.Confirm(ConfirmAction.CONFIRM_BROADCAST)) }, onBack = back,
                    onChangeFee = { dispatch(Action.Compose(ComposeAction.ChangeFee)) })
                Route.PAY_FROM, Route.CHANGE -> PayFromScreen(
                    ui, views.payFrom, views.change, whyCoinsCannotPay(ui, views.compose), views.compose.coinsRefused, dispatch, input, onBack = back,
                    route = r, atChange = payFromAtChange || r == Route.CHANGE, onChangeShown = { payFromAtChange = false },
                )
                Route.COINS -> CoinsScreen(
                    ui, views.coins,
                    CoinsCallbacks(
                        onSegment = { dispatch(Action.Ui(UiAction.SetCoinsSegment(it))) },
                        onCombineWallet = { dispatch(Action.Coins(CoinsAction.CONSOLIDATE_WALLET_OPEN)) },
                        onCombineSpending = { dispatch(Action.Coins(CoinsAction.SPENDING_CONSOLIDATE_OPEN)) },
                        onScanDeep = { dispatch(Action.Coins(CoinsAction.SPENDING_SCAN_DEEP)) },
                        onSendAllOut = { dispatch(Action.Settings(SettingsAction.SweepOpen)) },
                        onTransactions = { dispatch(Action.Ui(UiAction.OpenActivity)) },
                        onExternalWallets = { input(ViewInput.FundingReturn(Route.COINS)); dispatch(Action.Ui(UiAction.OpenFunding)) },
                        onRefresh = { dispatch(Action.Ui(if (ui.netBusy) UiAction.SyncBusyToast else UiAction.RefreshCoins)) },
                    ),
                )
                Route.SWEEP -> SweepScreen(ui, views.sweep, dispatch, input, onBack = back)
                Route.FUNDING_WALLETS -> FundingWalletsScreen(ui, dispatch, onBack = back)
                Route.FUNDING_WALLET -> FundingWalletScreen(ui, views.fundingWalletScreen, dispatch, input, onBack = back)
                Route.EXPORT_PSBT -> ExportPsbtScreen(ui, views.exportPsbt, dispatch, share, onBack = back)
                Route.IMPORT_SIGNED_PSBT -> ImportSignedPsbtScreen(ui, dispatch, onBack = back)
                Route.PRIVATE_KEYS -> PrivateKeysScreen(
                    ui, views.privateKeys,
                    onSelect = { dispatch(Action.PrivateKeys(PrivateKeysAction.PrivateSelect(it))) },
                    onPickNotebook = { dispatch(Action.PrivateKeys(PrivateKeysAction.PrivatePickNotebook(it))) },
                    onShowSeedQr = { input(ViewInput.RevealShowSeedqr(it)) },
                    // The value at the moment of the tap: the shell's own secret goes back to the shell, which writes
                    // the clipboard through the host's sensitive path. Kotlin never reveals it for the copy.
                    onCopy = { dispatch(privateKeyCopyAction(latest.value.privateKeys)) },
                    onBack = back,
                )
                Route.QUANTUM_KEYS -> QuantumKeysScreen(ui, views.quantumKeys, lockCheckUp, dispatch, input, onBack = back)
                // The shell goes to these only with its own switch for the new notebooks on.
                in NBK_ROUTES -> NbkScreens(
                    r, views.ui.status, views.nbkList, views.nbk, views.nbkAddBitcoin, views.nbkWrite, views.nbkContacts, views.nbkReview, views.nbkSent, views.nbkFaster,
                    NbkCardViews(views.nbkOwnCard, views.nbkRecordCard, views.nbkCardSettings, views.nbkStepReview, views.nbkAddContact, views.nbkContact, views.nbkCompare, views.nbkReceivedSats, views.nbkClose, views.nbkBitcoin),
                    views.nbkNotePage, nbkPlace, dispatch, sw, onShare = share,
                    // From the same snapshot as the views, so a page never takes the views after it left for its own.
                    leaving = r != route,
                )
                else -> PlaceholderScreen(
                    r, onBack = if (tab == null) back else null,
                )
            }
        }
    }
    // Dialogs stay inside the provider: their windows read the overlay security.
    // The scanner is a window of its own too, above any sheet or dialog its Scan button sat in; HoldSecure above
    // still flags the activity window for a secure scan, and the scanner's window carries the flag itself.
    if (Modal.SCANNING in modals) {
        ScannerWindow(
            hint = views.modalsView.scanHint,
            shellProgress = views.modalsView.scanProgress,
            scanSecure = views.modalsView.scanSecure,
            newSession = newScanSession,
            onCancel = { dispatch(Action.Ui(UiAction.CancelScan)) },
        )
    }
    if (Modal.NB_RENAME in modals) {
        NbRenameDialog(
            views.modalsView,
            onInput = { input(ViewInput.NbRenameInput(it)) },
            onSave = { dispatch(Action.Modals(ModalsAction.NbRenameSave(it))) },
            onCancel = { dispatch(Action.Ui(UiAction.NbRenameCancel)) },
            onDismiss = { dispatch(Action.Ui(UiAction.NavBack)) },
        )
    }
    if (Modal.FUND_RENAME in modals) {
        FundRenameDialog(
            views.modalsView,
            onInput = { input(ViewInput.FundRenameInput(it)) },
            onSave = { dispatch(Action.Modals(ModalsAction.FundRenameSave(it))) },
            onCancel = { dispatch(Action.Ui(UiAction.FundRenameCancel)) },
        )
    }
    if (Modal.PQ_BACKUP_CONFIRM in modals) {
        PqBackupConfirmDialog(
            onCopy = { dispatch(PQ_BACKUP_COPY_ACTION) },
            onCancel = { dispatch(Action.Ui(UiAction.NavBack)) },
        )
    }
    // One dialog for both steps: the shell's warning, then (after Reveal) the armor's QR.
    if (Modal.PQ_EXPORT_PRIVATE_CONFIRM in modals || Modal.PQ_IMPORTED_PRIVATE in modals) {
        PqExportPrivateDialog(
            views.modalsView,
            onReveal = { dispatch(PQ_EXPORT_REVEAL_ACTION) },
            onCopy = { dispatch(PQ_EXPORTED_COPY_ACTION) },
            onClose = { dispatch(Action.Ui(UiAction.NavBack)) },
        )
    }
    if (Modal.PQ_REPLACE_CONFIRM in modals) {
        PqReplaceConfirmDialog(
            lost = views.quantumKeys.pqKeyState == uniffi.graffito_shell.QuantumKeyState.LOST,
            lockCheckUp = lockCheckUp,
            onReplace = { dispatch(PQ_REPLACE_CONFIRM_ACTION) },
            onCancel = { dispatch(PQ_REPLACE_CANCEL_ACTION) },
        )
    }
    if (Modal.RESET_CONFIRM in modals) {
        ResetConfirmDialog(
            onConfirm = { dispatch(Action.Modals(ModalsAction.ResetIdentity)) },
            onCancel = { dispatch(Action.Ui(UiAction.NavBack)) },
            // Never by what the switch shows: a copy can be there while it is off. False without Google's backup.
            copyMayBeThere = ui.cloudBackupCopyMayBeThere,
        )
    }
    if (Modal.ASK_GOOGLE_BACKUP in modals) {
        AskGoogleBackupDialog(ui.cloudBackupAskBody, onAnswer = { dispatch(Action.Ui(UiAction.AnswerCloudBackupAsk(it))) })
    }
    if (Modal.REPLACE_GOOGLE_BACKUP in modals) {
        ReplaceGoogleBackupDialog(
            onConfirm = { dispatch(Action.Ui(UiAction.ConfirmReplaceCloudBackup)) },
            onCancel = { dispatch(Action.Ui(UiAction.CancelCloudBackupQuestion)) },
        )
    }
    if (Modal.REMOVE_OTHER_GOOGLE_BACKUP in modals) {
        RemoveOtherGoogleBackupDialog(
            onConfirm = { dispatch(Action.Ui(UiAction.ConfirmRemoveOtherCloudBackup)) },
            onCancel = { dispatch(Action.Ui(UiAction.CancelCloudBackupQuestion)) },
        )
    }
    if (Modal.RESTORE_FROM_BACKUP in modals) {
        RestoreFromBackupDialog(
            ui,
            onConfirm = { network, account -> dispatch(Action.Ui(UiAction.ConfirmRestore(network, account))) },
            onCancel = { dispatch(Action.Ui(UiAction.CancelRestore)) },
        )
    }
    if (Modal.RENAME_ADDRESS in modals) {
        RenameContactDialog(
            ui, views.modalsView,
            onName = { input(ViewInput.RenameInput(it)) },
            onPqText = { input(ViewInput.RenamePqInput(it)) },
            onPqSet = { dispatch(Action.Ui(UiAction.ContactPqSet(it))) },
            onPqRemove = { dispatch(Action.Ui(UiAction.ContactPqRemove)) },
            // The shell's own picker (the host's Storage Access Framework read) fills the key field.
            onPqFile = { dispatch(Action.Modals(ModalsAction.ContactPqFile)) },
            onSave = { dispatch(Action.Modals(ModalsAction.SaveRename(it))) },
            onCancel = { dispatch(Action.Ui(UiAction.CancelRename)) },
        )
    }
    if (Modal.CONFIRM_REMOVE_ADDRESS in modals) {
        RemoveContactDialog(
            ui, views.modalsView,
            onRemove = { dispatch(Action.Modals(ModalsAction.RemoveContact(it))) },
            onCancel = { dispatch(Action.Ui(UiAction.CancelRemove)) },
        )
    }
    if (Modal.BUMP_DIALOG in modals) {
        BumpDialog(
            views.modalsView,
            onRate = { val n = input(ViewInput.BumpRate(it)); dispatch(Action.Modals(ModalsAction.ActBumpRateChanged(it))); n },
            onConfirm = { dispatch(Action.Modals(ModalsAction.ActBumpConfirm)) },
            onCancel = { dispatch(Action.Ui(UiAction.NavBack)) },
        )
    }
    if (Modal.OVERSIZE in modals) {
        OversizeDialog(
            views.modalsView,
            onSwitch = { dispatch(Action.Modals(ModalsAction.OversizeBump)) },
            onDismiss = { dispatch(Action.Ui(UiAction.NavBack)) },
        )
    }
    if (Modal.QR_ZOOM in modals) {
        val rows = views.publicKeys.revealPublicRows
        // The shell's zoom flag does not say which QR was tapped: Home zooms the address; Public keys zooms the row tapped here.
        val tapped = if (route == Route.PUBLIC_KEYS) rows.firstOrNull { it.label == zoomedKey } ?: rows.firstOrNull() else null
        QrZoomDialog(
            when (route) {
                // "Add funds" on Compose / Pay from zooms the same receive address.
                Route.HOME, Route.COMPOSE, Route.PAY_FROM -> views.home.addressQr
                Route.PUBLIC_KEYS -> tapped?.qr
                else -> null
            },
            title = tapped?.label ?: "${views.home.notebookTitle.ifEmpty { "Notes" }} address",
            description = tapped?.let { "Enlarged QR code of ${it.label}" } ?: "Enlarged QR code of your receive address",
            onDismiss = { dispatch(Action.Ui(UiAction.NavBack)) },
        )
    }
    if (Modal.DICE_CLEAR_CONFIRM in modals) {
        DiceClearConfirmDialog(
            rolls = ui.diceCount,
            onConfirm = { rolls.clear(); dispatch(Action.Ui(UiAction.DiceClear)) },
            onKeep = { dispatch(Action.Ui(UiAction.NavBack)) },
        )
    }
    }
}

private tailrec fun android.content.Context.findActivity(): android.app.Activity? = when (this) {
    is android.app.Activity -> this
    is android.content.ContextWrapper -> baseContext.findActivity()
    else -> null
}
