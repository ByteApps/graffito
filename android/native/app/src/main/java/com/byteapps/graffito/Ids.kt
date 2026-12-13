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
    const val DOOR_CREATE_DEVICE = "onboarding.door-create-device"
    const val DOOR_CREATE_DICE = "onboarding.door-create-dice"
    const val DOOR_CREATE_WITH_SALT = "onboarding.door-create-with-salt"
    const val MORE_OPTIONS = "onboarding.more-options"
    const val MORE_OPTIONS_MENU = "onboarding.more-options-menu"
    const val CREATE_12 = "onboarding.create-12"
    const val CREATE_18 = "onboarding.create-18"
    const val CREATE_DICE = "onboarding.create-dice"
    const val OWN_RANDOMNESS = "onboarding.own-randomness"
    const val RANDOMNESS_FIELD = "onboarding.randomness-field"
    const val SAVED_KEY_NOTICE = "onboarding.saved-key-notice"

    const val PICK_ENTROPY_SOURCE = "entropy-source.pick-entropy-source"
    const val ENTROPY_DEVICE_ROW = "entropy-source.device-row"
    const val ENTROPY_DICE_ROW = "entropy-source.dice-row"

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
    const val QUIZ_WORD_1 = "quiz.word-field-1"
    const val QUIZ_WORD_2 = "quiz.word-field-2"
    const val QUIZ_WORD_3 = "quiz.word-field-3"
    /** The quiz word field `n` (1-based). */
    fun quizWordField(n: Int) = when (n) { 1 -> QUIZ_WORD_1; 2 -> QUIZ_WORD_2; else -> QUIZ_WORD_3 }

    // Import key.
    const val IMPORT_FIELD = "import-key.field"
    const val IMPORT_CONFIRM = "import-key.import-confirm"
    const val IMPORT_PASTE = "import-key.paste-import"
    const val IMPORT_SCAN = "import-key.import-scan"
    const val IMPORT_FILE = "import-key.import-file"
    const val IMPORT_FEEDBACK = "import-key.feedback"

    // Account picker. Previous and Next both send `accounts-page` (with -1 / +1).
    const val ACCOUNTS_PAGE = "account-picker.accounts-page"
    const val ACCOUNTS_SHOW_MORE = "account-picker.show-more-accounts"
    const val ACCOUNT_NAME_FIELD = "account-picker.name-field"
    fun accountRow(index: Int) = "account-picker.row.$index"

    // Modals.
    const val MODAL_DICE_CLEAR_CONFIRM = "modal.dice-clear-confirm"
    const val MODAL_TOAST = "modal.toast"
    const val MODAL_TOAST_TEXT = "modal.toast.text"

    // Wave 2: notebooks, home, note, activity, public keys.
    fun notebookRow(index: Int) = "notebooks.row.$index"
    fun notebookRowName(index: Int) = "notebooks.row.$index.name"
    fun notebookRowBalance(index: Int) = "notebooks.row.$index.balance"
    const val OPEN_NOTEBOOK = "notebooks.open-notebook"
    const val CREATE_NOTEBOOK = "notebooks.create-notebook"
    const val NB_RENAME_START = "notebooks.nb-rename-start"
    const val NB_ARCHIVE = "notebooks.nb-archive"
    const val OPEN_ACTIVITY = "ui.open-activity"
    const val REFRESH = "ui.refresh"
    const val REFRESH_NOTEBOOKS = "ui.refresh-notebooks"
    const val SYNC_BUSY_TOAST = "ui.sync-busy-toast"

    const val HOME_NOTEBOOK_TITLE = "home.notebook-title"
    const val HOME_ADDRESS = "home.address"
    const val HOME_BALANCE = "home.balance"
    const val COMPOSE_OPEN = "home.compose-open"
    const val OPEN_NOTE = "home.open-note"
    const val OPEN_NOTE_WEB_URL = "home.open-note-web-url"
    const val TOGGLE_SENDER = "home.toggle-sender"
    const val FROM_CHIP = "home.from-chip"
    /** "Only" on a sender row: `HomeAction::ShowOnlySenders`. */
    const val SHOW_ONLY_SENDERS = "home.show-only-senders"
    /** The note-published notice, shown once per `HomeView.published_seq` change. */
    const val PUBLISHED_NOTICE = "home.published-notice"
    fun homeNoteRow(index: Int) = "home.note-row.$index"
    fun homeNoteText(index: Int) = "home.note-row.$index.text"
    fun homeNoteStatus(index: Int) = "home.note-row.$index.status"

    const val NOTE_DETAIL = "note.detail"
    const val NOTE_STATUS = "note.status"
    const val NOTE_TXID = "note.txid"
    const val NOTE_REPLY = "note.reply-to-note"
    const val NOTE_REPLY_ALL = "note.reply-all-to-note"
    const val NOTE_OPEN_WEB = "note.open-note-web"
    const val NOTE_PASSPHRASE = "note.passphrase-field"
    const val NOTE_UNLOCK = "note.unlock-note"

    const val ACT_BUMP_OPEN = "activity.act-bump-open"
    const val ACT_RETRY = "ui.act-retry"
    const val ACT_EXPLORER = "ui.act-explorer"
    const val COPY_VALUE = "ui.copy-value"
    fun activityRow(index: Int) = "activity.row.$index"
    fun activityRowStatus(index: Int) = "activity.row.$index.status"

    const val PUBLIC_KEY_VALUE = "public-keys.value"

    const val MODAL_NB_RENAME = "modal.nb-rename"
    const val MODAL_NB_RENAME_FIELD = "modal.nb-rename.field"
    const val NB_RENAME_SAVE = "modals.nb-rename-save"
    const val NB_RENAME_CANCEL = "ui.nb-rename-cancel"
    const val MODAL_BUMP = "modal.bump-dialog"
    const val MODAL_BUMP_RATE = "modal.bump-dialog.rate-field"
    const val ACT_BUMP_CONFIRM = "modals.act-bump-confirm"
    const val MODAL_QR_ZOOM = "modal.qr-zoom"
    /** The "Show notes from" sheet: the nearest generated id is the sender toggle it sends. */
    const val SENDER_SHEET = "home.toggle-sender"

    /** Every constant above, for the identifier test. */
    val constants: List<String> = listOf(
        NAV_BACK, TERMS_ACCEPT, TAB_NOTES, TAB_WALLET, TAB_SETTINGS,
        DOOR_CREATE_DEVICE, DOOR_CREATE_DICE, DOOR_CREATE_WITH_SALT, MORE_OPTIONS, MORE_OPTIONS_MENU, CREATE_12, CREATE_18, CREATE_DICE,
        OWN_RANDOMNESS, RANDOMNESS_FIELD, SAVED_KEY_NOTICE, ENTROPY_DEVICE_ROW, ENTROPY_DICE_ROW, QUIZ_WORD_1, QUIZ_WORD_2, QUIZ_WORD_3,
        IMPORT_FEEDBACK, ACCOUNTS_SHOW_MORE, ACCOUNT_NAME_FIELD,
        DOOR_CREATE, DOOR_IMPORT, RESTORE_SAVED_KEY, STATUS, PICK_ENTROPY_SOURCE,
        DICE_COUNT, DICE_UNDO, DICE_CONTINUE, DICE_CLEAR, OPEN_DICE_CLEAR_CONFIRM,
        BACKUP_WORDS, BACKUP_CONTINUE, REGENERATE_WORDS, COPY_TEXT, QUIZ_PROMPT, QUIZ_ANSWER, QUIZ_SUBMIT,
        IMPORT_FIELD, IMPORT_CONFIRM, IMPORT_PASTE, IMPORT_SCAN, IMPORT_FILE, ACCOUNTS_PAGE,
        MODAL_DICE_CLEAR_CONFIRM, MODAL_TOAST, MODAL_TOAST_TEXT,
        OPEN_NOTEBOOK, CREATE_NOTEBOOK, NB_RENAME_START, NB_ARCHIVE, OPEN_ACTIVITY, REFRESH, REFRESH_NOTEBOOKS, SYNC_BUSY_TOAST,
        HOME_NOTEBOOK_TITLE, HOME_ADDRESS, HOME_BALANCE, COMPOSE_OPEN, OPEN_NOTE, OPEN_NOTE_WEB_URL, TOGGLE_SENDER, FROM_CHIP, SHOW_ONLY_SENDERS, PUBLISHED_NOTICE,
        NOTE_DETAIL, NOTE_STATUS, NOTE_TXID, NOTE_REPLY, NOTE_REPLY_ALL, NOTE_OPEN_WEB, NOTE_PASSPHRASE, NOTE_UNLOCK,
        ACT_BUMP_OPEN, ACT_RETRY, ACT_EXPLORER, COPY_VALUE, PUBLIC_KEY_VALUE,
        MODAL_NB_RENAME, MODAL_NB_RENAME_FIELD, NB_RENAME_SAVE, NB_RENAME_CANCEL, MODAL_BUMP, MODAL_BUMP_RATE, ACT_BUMP_CONFIRM, MODAL_QR_ZOOM, SENDER_SHEET,
    )
}
