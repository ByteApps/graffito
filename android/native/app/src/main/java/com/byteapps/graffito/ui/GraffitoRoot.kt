package com.byteapps.graffito.ui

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
import com.byteapps.graffito.ui.screens.AccountPickerScreen
import com.byteapps.graffito.ui.screens.BackupWordsScreen
import com.byteapps.graffito.ui.screens.DiceClearConfirmDialog
import com.byteapps.graffito.ui.screens.DiceScreen
import com.byteapps.graffito.ui.screens.EntropySourceScreen
import com.byteapps.graffito.ui.screens.ImportKeyScreen
import com.byteapps.graffito.ui.screens.InfoScreen
import com.byteapps.graffito.ui.screens.OnboardingScreen
import com.byteapps.graffito.ui.screens.PlaceholderScreen
import com.byteapps.graffito.ui.screens.QuizScreen
import com.byteapps.graffito.ui.screens.TermsScreen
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
        else -> this
    }

    companion object {
        /** A snapshot of an app's current views (tests and previews). */
        fun of(app: GraffitoApp) = ScreenViews(
            app.ui(), app.openModals(), app.info(), app.terms(), app.onboarding(), app.entropySource(),
            app.dice(), app.backupWords(), app.quiz(), app.importKey(), app.accountPicker(),
        )
    }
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
    when {
        failure != null -> FailedScreen(failure!!, onRestart = model::restart)
        !ready || views == null -> StartingScreen()
        else -> GraffitoContent(
            views!!,
            secureWindow = model.host.secureWindow,
            dispatch = model::dispatch,
            input = model::input,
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
            Modifier.safeDrawingPadding().padding(24.dp), verticalArrangement = Arrangement.spacedBy(16.dp, Alignment.CenterVertically),
            horizontalAlignment = Alignment.CenterHorizontally,
        ) {
            Text("Something went wrong", style = MaterialTheme.typography.headlineSmall, textAlign = TextAlign.Center)
            Text(message, style = MaterialTheme.typography.bodyLarge, textAlign = TextAlign.Center)
            Text("Your notes and key are stored safely and are not affected.", style = MaterialTheme.typography.bodyMedium, textAlign = TextAlign.Center)
            Button(onClick = onRestart, modifier = Modifier.padding(top = 8.dp)) { Text("Restart") }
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
    input: (ViewInput) -> Unit = {},
    onSecureScreen: (Boolean) -> Unit = {},
    secureWindow: SecureWindow? = null,
) {
    val ui = views.ui
    val modals = views.modals
    val route = ui.screen

    // Roots the shell refuses back on (notebook list, onboarding, the
    // first-run terms gate): leave back to the system (exit the app) unless
    // an overlay is open, which back closes.
    val shellHandlesBack = modals.isNotEmpty() || !(
        route == Route.NOTEBOOKS || route == Route.ONBOARDING ||
            (route == Route.TERMS && ui.termsAcceptMode)
        )
    BackHandler(enabled = shellHandlesBack) { dispatch(Action.Ui(UiAction.NavBack)) }

    // Screens that show key material are capture-proof (the Slint app's list).
    val secure = route == Route.BACKUP_WORDS || route == Route.PRIVATE_KEYS || Modal.PQ_IMPORTED_PRIVATE in modals
    LaunchedEffect(secure) { onSecureScreen(secure) }
    // The window flag itself does not wait for the shell: the UI holds it while any secure
    // content is composed (see SecureWindow). Without a host-owned one (tests, previews) the
    // content binds its own to the activity's window.
    val ownSecure = remember { SecureWindow() }
    val sw = secureWindow ?: ownSecure
    if (secureWindow == null) {
        val activity = androidx.compose.ui.platform.LocalContext.current.findActivity()
        androidx.compose.runtime.DisposableEffect(activity) { sw.bind(activity?.window); onDispose { sw.bind(null) } }
    }
    if (Modal.PQ_IMPORTED_PRIVATE in modals) HoldSecure(sw)

    // The shell's toast (copy confirmations), and a local notice for what this
    // build cannot do yet.
    var notice by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(notice) { if (notice != null) { delay(3000); notice = null } }
    val message = notice ?: ui.toastText.takeIf { ui.toastOpen }

    val tab = Tab.of(route)
    Scaffold(
        modifier = Modifier.semantics { testTagsAsResourceId = true },
        contentWindowInsets = WindowInsets(0),
        bottomBar = { if (tab != null) GraffitoNavigationBar(tab) { dispatch(it) } },
        snackbarHost = {
            if (message != null) {
                Snackbar(Modifier.padding(16.dp).testTag(Ids.MODAL_TOAST)) { Text(message, Modifier.testTag(Ids.MODAL_TOAST_TEXT)) }
            }
        },
    ) { inner ->
        AnimatedContent(
            targetState = route,
            modifier = Modifier.padding(inner).consumeWindowInsets(inner),
            transitionSpec = { fadeIn() togetherWith fadeOut() },
            label = "route",
        ) { r ->
            val back = { dispatch(Action.Ui(UiAction.NavBack)) }
            val columns = if (LocalConfiguration.current.screenWidthDp >= 600) 3 else 2
            // The outgoing screen stays composed through the exit transition, so it keeps the flag.
            if (r == Route.BACKUP_WORDS || r == Route.PRIVATE_KEYS) HoldSecure(sw)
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
                    onRestore = { dispatch(Action.Onboarding(OnboardingAction.RestoreSavedKey)) },
                    onImport = { dispatch(Action.Onboarding(OnboardingAction.DoorImport)) },
                    onCreate = { dispatch(Action.Onboarding(OnboardingAction.DoorCreate(it))) },
                    // Dice: choose the 24-word seed, then the dice source, in order (no contract change).
                    onDice = {
                        dispatch(Action.Onboarding(OnboardingAction.DoorCreate(24)))
                        dispatch(Action.EntropySource(EntropySourceAction.PickEntropySource("dice")))
                    },
                )
                Route.ENTROPY_SOURCE -> EntropySourceScreen(
                    views.entropySource, ui.newWordCount,
                    onPick = { dispatch(Action.EntropySource(EntropySourceAction.PickEntropySource(it))) },
                    onBack = back,
                )
                Route.DICE -> DiceScreen(
                    views.dice, ui.diceCount, ui.newWordCount, ui.diceHash,
                    onRoll = { dispatch(Action.Ui(UiAction.DiceRoll(it))) },
                    onUndo = { dispatch(Action.Dice(DiceAction.DICE_UNDO)) },
                    onStartOver = {
                        dispatch(Action.Ui(if (ui.diceCount > 5) UiAction.OpenDiceClearConfirm else UiAction.DiceClear))
                    },
                    onContinue = { dispatch(Action.Dice(DiceAction.DICE_CONTINUE)) },
                    onBack = back,
                )
                Route.BACKUP_WORDS -> BackupWordsScreen(
                    views.backupWords, ui.backupWordList.reveal(), columns,
                    onCopy = { dispatch(Action.Ui(UiAction.CopyText("backup-words", ui.backupWords))) },
                    onAdvanced = { input(ViewInput.AdvancedExpanded(it)) },
                    onSalt = { input(ViewInput.EntropySalt(RedactedSecret(it))) },
                    onRegenerate = { dispatch(Action.BackupWords(BackupWordsAction.REGENERATE_WORDS)) },
                    onContinue = { dispatch(Action.BackupWords(BackupWordsAction.BACKUP_CONTINUE)) },
                    onBack = back,
                )
                Route.QUIZ -> QuizScreen(
                    views.quiz, ui.status,
                    onAnswer = { input(ViewInput.QuizAnswer(RedactedSecret(it))) },
                    onSubmit = { dispatch(Action.Quiz(QuizAction.QuizSubmit(RedactedSecret(it)))) },
                    onBack = back,
                )
                Route.IMPORT_KEY -> ImportKeyScreen(
                    views.importKey,
                    onText = {
                        // The field's text, then the live-detection action, in order.
                        input(ViewInput.ImportText(RedactedSecret(it)))
                        dispatch(Action.ImportKey(ImportKeyAction.ImportChanged(RedactedSecret(it))))
                    },
                    onPaste = { dispatch(Action.ImportKey(ImportKeyAction.PasteImport)) },
                    // TODO(contract): camera frames need a Rust QR decoder on the bridge (see the Wave 1 report).
                    onScan = {
                        dispatch(Action.ImportKey(ImportKeyAction.ImportScan))
                        notice = "QR scanning is not available in this build yet. Paste the key or open a file."
                    },
                    onFile = { dispatch(Action.ImportKey(ImportKeyAction.ImportFile)) },
                    onConfirm = { dispatch(Action.ImportKey(ImportKeyAction.ImportConfirm(RedactedSecret(it)))) },
                    onBack = back,
                )
                Route.ACCOUNT_PICKER -> AccountPickerScreen(
                    views.accountPicker,
                    onName = { input(ViewInput.NbCreateName(it)) },
                    onPick = { dispatch(Action.AccountPicker(AccountPickerAction.PickAccount(it))) },
                    onPage = { dispatch(Action.AccountPicker(AccountPickerAction.AccountsPage(it))) },
                    onBack = back,
                )
                else -> PlaceholderScreen(r, onBack = if (tab == null) back else null)
            }
        }
    }
    if (Modal.DICE_CLEAR_CONFIRM in modals) {
        DiceClearConfirmDialog(
            rolls = ui.diceCount,
            onConfirm = { dispatch(Action.Ui(UiAction.DiceClear)) },
            onKeep = { dispatch(Action.Ui(UiAction.NavBack)) },
        )
    }
}

private tailrec fun android.content.Context.findActivity(): android.app.Activity? = when (this) {
    is android.app.Activity -> this
    is android.content.ContextWrapper -> baseContext.findActivity()
    else -> null
}
