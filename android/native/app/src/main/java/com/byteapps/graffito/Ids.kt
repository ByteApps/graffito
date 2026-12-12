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

    // Onboarding. `door-create` carries the word count as an argument, so the
    // 24-, 12- and 18-word rows share the tag (a test picks one by its text).
    const val DOOR_CREATE = "onboarding.door-create"
    const val DOOR_IMPORT = "onboarding.door-import"
    const val RESTORE_SAVED_KEY = "onboarding.restore-saved-key"
    const val STATUS = "ui.status"

    const val PICK_ENTROPY_SOURCE = "entropy-source.pick-entropy-source"

    // Dice.
    const val DICE_COUNT = "dice.count"
    const val DICE_UNDO = "dice.dice-undo"
    const val DICE_CONTINUE = "dice.dice-continue"
    const val DICE_CLEAR = "ui.dice-clear"
    const val OPEN_DICE_CLEAR_CONFIRM = "ui.open-dice-clear-confirm"
    fun diceFace(n: Int) = "dice.face.$n"

    // Backup words, quiz.
    const val BACKUP_WORDS = "backup-words.words"
    const val BACKUP_CONTINUE = "backup-words.backup-continue"
    const val REGENERATE_WORDS = "backup-words.regenerate-words"
    const val COPY_TEXT = "ui.copy-text"
    const val QUIZ_PROMPT = "quiz.prompt"
    const val QUIZ_ANSWER = "quiz.answer-field"
    const val QUIZ_SUBMIT = "quiz.quiz-submit"

    // Import key.
    const val IMPORT_FIELD = "import-key.field"
    const val IMPORT_CONFIRM = "import-key.import-confirm"
    const val IMPORT_PASTE = "import-key.paste-import"
    const val IMPORT_SCAN = "import-key.import-scan"
    const val IMPORT_FILE = "import-key.import-file"

    // Account picker. Previous and Next both send `accounts-page` (with -1 / +1).
    const val ACCOUNTS_PAGE = "account-picker.accounts-page"
    fun accountRow(index: Int) = "account-picker.row.$index"

    // Modals.
    const val MODAL_DICE_CLEAR_CONFIRM = "modal.dice-clear-confirm"
    const val MODAL_TOAST = "modal.toast"
    const val MODAL_TOAST_TEXT = "modal.toast.text"

    /** Every constant above, for the identifier test. */
    val constants: List<String> = listOf(
        NAV_BACK, TERMS_ACCEPT, TAB_NOTES, TAB_WALLET, TAB_SETTINGS,
        DOOR_CREATE, DOOR_IMPORT, RESTORE_SAVED_KEY, STATUS, PICK_ENTROPY_SOURCE,
        DICE_COUNT, DICE_UNDO, DICE_CONTINUE, DICE_CLEAR, OPEN_DICE_CLEAR_CONFIRM,
        BACKUP_WORDS, BACKUP_CONTINUE, REGENERATE_WORDS, COPY_TEXT, QUIZ_PROMPT, QUIZ_ANSWER, QUIZ_SUBMIT,
        IMPORT_FIELD, IMPORT_CONFIRM, IMPORT_PASTE, IMPORT_SCAN, IMPORT_FILE, ACCOUNTS_PAGE,
        MODAL_DICE_CLEAR_CONFIRM, MODAL_TOAST, MODAL_TOAST_TEXT,
    )
}
