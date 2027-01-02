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
    const val DOOR_CREATE_DICE_MIXED = "onboarding.door-create-dice-mixed"
    const val DOOR_CREATE_WITH_SALT = "onboarding.door-create-with-salt"
    const val MORE_OPTIONS = "onboarding.more-options"
    const val WELCOME_PROGRESS = "onboarding.progress"
    const val MORE_OPTIONS_MENU = "onboarding.more-options-menu"
    const val CREATE_12 = "onboarding.create-12"
    const val CREATE_18 = "onboarding.create-18"
    const val OWN_RANDOMNESS = "onboarding.own-randomness"
    const val RANDOMNESS_FIELD = "onboarding.randomness-field"
    const val SAVED_KEY_NOTICE = "onboarding.saved-key-notice"
    /** The persistent key-lost card on Welcome (`OnboardingView.keyLost`). */
    const val KEY_LOST_CARD = "onboarding.key-lost-card"
    const val KEY_LOST_RESTORE = "onboarding.key-lost-restore"
    const val KEY_LOST_CREATE = "onboarding.key-lost-create"
    const val KEY_LOST_CONFIRM = "onboarding.key-lost-confirm"
    const val KEY_LOST_CONFIRM_CREATE = "onboarding.key-lost-confirm-create"

    const val PICK_ENTROPY_SOURCE = "entropy-source.pick-entropy-source"
    const val ENTROPY_DEVICE_ROW = "entropy-source.device-row"
    const val ENTROPY_DICE_ROW = "entropy-source.dice-row"

    // The key's copy in the Google backup: the switch and its buttons, the questions about it, and the restore's two.
    /** The switch, on the recovery phrase and import pages and in Settings (the action keeps its first name). */
    const val SET_CLOUD_BACKUP = "ui.set-icloud-backup"
    const val KEEP_CLOUD_BACKUP_OFF = "ui.keep-cloud-backup-off"
    const val REMOVE_OTHER_CLOUD_BACKUP = "ui.remove-other-cloud-backup"
    /** Opens the phone's own screen lock setting (Settings and Welcome). */
    const val SET_SCREEN_LOCK = "ui.set-screen-lock"
    const val MODAL_ASK_GOOGLE_BACKUP = "modal.ask-google-backup"
    /** Both answers of the one question; a test picks one by its text. */
    const val ANSWER_CLOUD_BACKUP_ASK = "ui.answer-cloud-backup-ask"
    const val MODAL_REPLACE_GOOGLE_BACKUP = "modal.replace-google-backup"
    const val CONFIRM_REPLACE_CLOUD_BACKUP = "ui.confirm-replace-cloud-backup"
    const val MODAL_REMOVE_OTHER_GOOGLE_BACKUP = "modal.remove-other-google-backup"
    const val CONFIRM_REMOVE_OTHER_CLOUD_BACKUP = "ui.confirm-remove-other-cloud-backup"
    const val CANCEL_CLOUD_BACKUP_QUESTION = "ui.cancel-cloud-backup-question"
    const val MODAL_RESTORE_FROM_BACKUP = "modal.restore-from-backup"
    const val RESTORE_ACCOUNT_FIELD = "modal.restore-from-backup.account-field"
    const val RESTORE_REFUSED = "modal.restore-from-backup.refused"
    fun restoreNetwork(name: String) = "modal.restore-from-backup.network.$name"
    const val CONFIRM_RESTORE = "ui.confirm-restore"
    const val CANCEL_RESTORE = "ui.cancel-restore"

    // Dice.
    const val DICE_COUNT = "dice.count"
    /** The "Dice only" row, switch and words together. */
    const val DICE_ONLY_SWITCH = "dice.only-switch"
    const val DICE_FINGERPRINT = "dice.fingerprint"
    const val DICE_WARNING = "dice.warning"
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
    fun importSuggestion(n: Int) = "import-key.suggestion.$n"

    // Account picker. Previous and Next both send `accounts-page` (with -1 / +1).
    const val ACCOUNTS_PAGE = "account-picker.accounts-page"
    const val ACCOUNTS_SHOW_MORE = "account-picker.show-more-accounts"
    const val ACCOUNT_NAME_FIELD = "account-picker.name-field"
    fun accountRow(index: Int) = "account-picker.row.$index"

    // Modals.
    const val MODAL_DICE_CLEAR_CONFIRM = "modal.dice-clear-confirm"
    /** The shell's question before an import, and its two answers. */
    const val MODAL_IMPORT_QUESTION = "modal.import-question"
    const val IMPORT_QUESTION_ACCEPT = "ui.import-question-accept"
    const val IMPORT_QUESTION_CANCEL = "ui.import-question-cancel"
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

    // Wave 3: settings, contacts and their dialogs.
    const val OPEN_ACCOUNT_PICKER = "settings.open-account-picker"
    const val REVEAL_PUBLIC = "settings.reveal-public"
    const val REVEAL_PRIVATE = "settings.reveal-private"
    const val OPEN_PQ_KEYS = "settings.open-pq-keys"
    const val OPEN_CONTACTS = "settings.open-contacts"
    const val OPEN_INFO = "settings.open-info"
    const val OPEN_SOURCE = "settings.open-source"
    const val OPEN_RESET_CONFIRM = "ui.open-reset-confirm"
    /** Where the phone reports the key is kept (a label), in the Recovery phrase row. */
    const val KEY_STORAGE = "settings.key-storage"
    /** The selected network's name (a label); the choices are `settings.set-network`. */
    const val SETTINGS_NETWORK = "settings.network"
    const val SET_NETWORK = "settings.set-network"
    const val SET_NODE_PRESET = "settings.set-node-preset"
    const val NODE_ADDRESS_FIELD = "settings.node-address-field"
    const val NODE_USER_FIELD = "settings.node-user-field"
    const val NODE_PASS_FIELD = "settings.node-pass-field"
    const val NODE_HEALTH = "settings.node-health"
    const val NODE_HEALTH_CAVEAT = "settings.node-health-caveat"
    const val SET_NODE_CORE_CREDS = "settings.set-node-core-creds"
    const val SET_NODE_CORE_SAVE_CREDS = "settings.set-node-core-save-creds"
    const val SET_NODE_ADDRESS = "settings.set-node-address"
    const val SET_NODE_ELECTRUM_ADDRESS = "settings.set-node-electrum-address"
    const val SET_NODE_CUSTOM = "settings.set-node-custom"
    const val SET_EXPLORER_PRESET = "settings.set-explorer-preset"
    const val SET_EXPLORER_CUSTOM = "settings.set-explorer-custom"
    const val SET_CHUNK = "settings.set-chunk"
    const val SET_LOCKTIME = "settings.set-locktime"
    const val SET_COMPOSE_DEFAULT_VISIBILITY = "settings.set-compose-default-visibility"
    const val SET_COMPOSE_DEFAULT_FEE = "settings.set-compose-default-fee"
    const val SET_COMPOSE_DEFAULT_GIFT = "settings.set-compose-default-gift"
    const val SET_COMPOSE_DEFAULT_PAYFROM = "settings.set-compose-default-payfrom"
    const val SET_COMPOSE_DEFAULT_COINS = "settings.set-compose-default-coins"
    const val SET_COMPOSE_DEFAULT_PQ_MLKEM = "settings.set-compose-default-pq-mlkem"
    const val SET_BLOCK_SCREENSHOTS = "settings.set-block-screenshots"
    const val SET_ASK_TO_UNLOCK = "settings.set-ask-to-unlock"

    const val PICK_CONTACT = "contacts.pick-contact"
    const val CONTACT_SCAN = "contacts.contact-scan"
    const val CONFIRM_REMOVE = "contacts.confirm-remove"
    const val START_RENAME = "ui.start-rename"
    fun contactRow(index: Int) = "contacts.row.$index"
    fun contactRowName(index: Int) = "contacts.row.$index.name"

    const val MODAL_RESET_CONFIRM = "modal.reset-confirm"
    const val RESET_IDENTITY = "modals.reset-identity"
    const val MODAL_RENAME_ADDRESS = "modal.rename-address"
    const val MODAL_RENAME_ADDRESS_FIELD = "modal.rename-address.field"
    const val SAVE_RENAME = "modals.save-rename"
    const val CANCEL_RENAME = "ui.cancel-rename"
    const val CONTACT_PQ_SET = "ui.contact-pq-set"
    const val CONTACT_PQ_REMOVE = "ui.contact-pq-remove"
    const val CONTACT_PQ_FILE = "modals.contact-pq-file"
    const val MODAL_CONFIRM_REMOVE = "modal.confirm-remove-address"
    const val REMOVE_CONTACT = "modals.remove-contact"
    const val CANCEL_REMOVE = "ui.cancel-remove"

    // Wave 4 (write path): compose, its per-note sheets, confirm, pay from, change.
    const val COMPOSE_TEXT = "compose.text-field"
    const val COMPOSE_RECIPIENT = "compose.recipient-field"
    const val COMPOSE_PASSPHRASE = "compose.passphrase-field"
    const val ADD_RECIPIENT = "compose.add-recipient-open"
    const val REMOVE_CHIP = "compose.remove-chip"
    const val CARD_TOGGLE = "compose.card-toggle"
    const val CARD_ROW = "compose.card-row"
    const val COMPOSE_RESET = "compose.compose-reset-overrides"
    const val COMPOSE_EDIT_DEFAULTS = "compose.compose-edit-defaults"
    const val COMPOSE_CHANGE_FEE = "compose.change-fee"
    const val COMPOSE_LARGER_PIECES = "compose.larger-pieces"
    const val COMPOSE_ADD_FUNDS = "compose.add-funds"
    const val COMPOSE_SEND = "compose.compose-send"
    const val COMPOSE_SEND_SPENDING = "compose.spending-compose-send"
    const val COMPOSE_SEND_MIXED = "compose.compose-send-mixed"
    const val FUND_BUILD = "compose.fund-build"
    const val OPEN_FUNDING = "ui.open-funding"
    const val OPEN_FUNDING_SCREEN = "compose.open-funding-screen"
    const val OPEN_CHANGE = "compose.change-open"
    const val SET_VISIBILITY = "compose.set-compose-visibility"
    const val SET_FEE_TIER = "compose.set-fee-tier"
    const val SET_FEE_RATE = "compose.set-fee-rate"
    const val SET_GIFT = "compose.set-compose-gift"
    const val SET_PASSPHRASE_ENABLED = "compose.set-passphrase-enabled"
    const val GENERATE_PASSPHRASE = "compose.pq-generate-passphrase"
    const val COPY_PASSPHRASE = "compose.pq-passphrase-copy"
    const val SET_PW_COST = "compose.pq-pw-cost-changed"
    const val SET_MLKEM = "compose.pq-mlkem-toggled"
    const val SHEET_DONE = "compose.sheet-done"
    const val SET_PAY_FROM = "ui.set-pay-from"
    /** The custom change address field (its edits send `UiAction::ComposeChanged`). */
    const val CHANGE_ADDRESS_FIELD = "ui.compose-changed"
    const val CHANGE_PICK = "change.change-pick"
    const val CONFIRM_BROADCAST = "confirm.confirm-broadcast"
    const val CONFIRM_SUMMARY = "confirm.summary"
    const val MODAL_OVERSIZE = "modal.oversize"
    const val OVERSIZE_BUMP = "modals.oversize-bump"
    const val PAYFROM_EXPAND = "pay-from.payfrom-expand"
    const val TOGGLE_COIN = "pay-from.toggle-coin"
    const val SET_COIN_STRATEGY = "pay-from.set-coin-strategy"
    const val FUNDING_REFRESH = "pay-from.funding-refresh"
    fun payFromCoinRow(index: Int) = "pay-from.coin-row.$index"
    // External wallets, the PSBT hand-off (Wave 5B).
    const val FUNDING_ADD = "funding-wallets.add-funding-wallet"
    const val FUNDING_REMOVE = "funding-wallets.remove-funding-wallet"
    const val FUNDING_REFRESH_WALLET = "funding-wallets.refresh-funding-wallet"
    const val FUNDING_RENAME = "funding-wallets.fund-rename-start"
    fun fundingWalletRow(key: String) = "funding-wallets.row.$key"
    const val FUNDING_DESCRIPTOR_FIELD = "funding-wallet.descriptor-field"
    const val FUNDING_FILE = "funding-wallet-screen.funding-file"
    const val FUNDING_SAVE = "funding-wallet-screen.funding-use"
    const val MODAL_FUND_RENAME = "modal.fund-rename"
    const val MODAL_FUND_RENAME_FIELD = "modal.fund-rename.field"
    const val FUND_RENAME_SAVE = "modals.fund-rename-save"
    const val FUND_RENAME_CANCEL = "ui.fund-rename-cancel"
    const val PSBT_BASE64 = "export-psbt.base64"
    const val PSBT_SAVE = "export-psbt.psbt-save"
    const val PSBT_GOTO_IMPORT = "export-psbt.psbt-goto-import"
    const val PSBT_COPY = "ui.psbt-copy"
    const val PSBT_LOADED = "ui.psbt-loaded"
    const val PSBT_IMPORT_FILE = "import-signed-psbt.psbt-import-file"
    const val PSBT_IMPORT_FIELD = "import-signed-psbt.field"
    // QR scanning: the overlay, its hint and Cancel, and the scan buttons of the four screens that offer it.
    const val MODAL_SCANNING = "modal.scanning"
    const val SCAN_HINT = "modal.scanning.hint"
    const val CANCEL_SCAN = "ui.cancel-scan"
    const val CHANGE_SCAN = "change.change-scan"
    const val FUNDING_SCAN = "funding-wallet-screen.funding-scan"
    const val PSBT_IMPORT_SCAN = "import-signed-psbt.psbt-import-scan"

    // Coins (the Wallet tab) and the sweep / consolidate form.
    const val COINS_SUMMARY = "coins.summary"
    fun coinsRow(index: Int) = "coins.row.$index"
    const val CONSOLIDATE_WALLET_OPEN = "coins.consolidate-wallet-open"
    const val SPENDING_CONSOLIDATE_OPEN = "coins.spending-consolidate-open"
    const val SPENDING_SCAN_DEEP = "coins.spending-scan-deep"
    const val REFRESH_COINS = "ui.refresh-coins"
    const val SET_COINS_SEGMENT = "ui.set-coins-segment"
    const val SWEEP_OPEN = "settings.sweep-open"
    const val SWEEP_SEND = "sweep.sweep-send"
    const val SET_SWEEP_TIER = "sweep.set-sweep-tier"
    const val SWEEP_RATE_FIELD = "sweep.rate-field"
    const val SET_SWEEP_LOCKTIME = "sweep.set-sweep-locktime"
    const val TOGGLE_SWEEP_FUND_EXTERNAL = "sweep.toggle-sweep-fund-external"

    // ---- Wave 6: private keys and quantum keys
    /** The shown private key, word grid or value box (secret). */
    const val PRIVATE_KEY_VALUE = "private-keys.value"
    const val PRIVATE_KEY_QR = "private-keys.qr"
    const val PRIVATE_KEY_COPY = "private-keys.copy-secret"
    const val PRIVATE_KEY_SEEDQR_TOGGLE = "private-keys.seedqr-toggle"
    /** A format chip: recovery, xprv, hex or wif (the shell's `PrivateSelect` argument). */
    fun privateKeyFormat(format: String) = "private-keys.format.$format"
    fun privateKeyNotebookRow(index: Int) = "private-keys.notebook-row.$index"
    const val PQ_FINGERPRINT = "quantum-keys.fingerprint"
    const val PQ_COPY_PUBLIC = "quantum-keys.pq-copy-public"
    const val PQ_ADVANCED_TOGGLE = "quantum-keys.advanced-toggle"
    /** A level card: 512, 768 or 1024 (the shell's `PqSetLevel` argument). */
    fun pqLevel(level: String) = "quantum-keys.level.$level"
    const val PQ_MY_KEY = "quantum-keys.my-key"
    const val PQ_IMPORTED_COPY_PUBLIC = "quantum-keys.pq-imported-copy-public"
    const val PQ_EXTRA_FIELD = "quantum-keys.extra-field"
    const val PQ_GENERATE = "quantum-keys.pq-generate"
    const val PQ_IMPORT_FIELD = "quantum-keys.import-field"
    const val PQ_IMPORT_PASTE = "quantum-keys.pq-import-paste"
    const val PQ_IMPORT_FILE = "quantum-keys.pq-import-file"
    const val PQ_IMPORT_SUBMIT = "quantum-keys.pq-import-submit"
    const val PQ_ERROR = "quantum-keys.error"
    const val MODAL_PQ_REPLACE = "modal.pq-replace-confirm"
    const val PQ_REPLACE_CONFIRM = "ui.pq-replace-confirm"
    const val PQ_REPLACE_CANCEL = "modals.pq-replace-cancel"
    // The seed-derived key's optional backup (Copy only on a phone, as the Slint app's mobile build).
    const val PQ_OPEN_BACKUP = "ui.open-pq-backup-confirm"
    const val MODAL_PQ_BACKUP = "modal.pq-backup-confirm"
    const val PQ_BACKUP_COPY = "modals.pq-copy-private"
    // "My quantum key": export (warning, then reveal) and remove.
    const val PQ_OPEN_EXPORT = "ui.open-pq-export-private-confirm"
    const val MODAL_PQ_EXPORT = "modal.pq-export-private-confirm"
    const val PQ_EXPORT_REVEAL = "modals.pq-imported-reveal-private"
    const val MODAL_PQ_EXPORTED = "modal.pq-imported-private"
    const val PQ_EXPORTED_QR = "modal.pq-imported-private.qr"
    const val PQ_EXPORTED_COPY = "modals.pq-imported-copy-private"
    const val PQ_EXPORTED_DONE = "ui.pq-imported-hide-private"
    const val PQ_REMOVE_KEY = "quantum-keys.remove-key"
    const val PQ_REMOVE_DIALOG = "quantum-keys.remove-confirm"
    const val PQ_REMOVE_CONFIRM = "quantum-keys.pq-import-remove"
    const val PQ_REMOVE_CANCEL = "quantum-keys.remove-cancel"

    // The new notebooks: their list, one notebook, "Add bitcoin".
    const val NBK_REFRESH_LIST = "nbk.refresh-list"
    const val NBK_REFRESH = "nbk.refresh"
    const val NBK_UNLOCK = "nbk.unlock"
    const val NBK_OPEN = "nbk.open"
    const val NBK_CREATE = "nbk.create"
    const val NBK_RENAME = "nbk.rename-start"
    const val NBK_ARCHIVE = "nbk.archive"
    const val NBK_LOOK_FURTHER = "nbk.look-further"
    const val NBK_NEW_REASON = "nbk.new-reason"
    const val NBK_STATUS = "nbk.status"
    const val NBK_BITCOIN = "nbk.bitcoin"
    const val NBK_ADD_BITCOIN = "nbk.add-bitcoin"
    const val NBK_SEARCH_AGAIN = "nbk.search-again"
    const val NBK_WRITE_NOTE = "nbk.write-note"
    const val NBK_OWN_CARD = "nbk.own-card"
    const val NBK_OPEN_NOTE = "nbk.open-note"
    const val NBK_ABOUT_SENDER = "nbk.about-sender"
    const val NBK_ABOUT_SENDER_BUTTON = "nbk.about-sender-button"
    const val NBK_PASSWORD_ERROR = "nbk.password-error"
    const val NBK_GIVE_UP = "nbk.give-up"
    const val NBK_SEND_AGAIN = "nbk.send-again"
    const val NBK_FASTER = "nbk.faster"
    const val NBK_TOLD_OF_LOST = "nbk.told-of-lost"
    const val NBK_TOLD_OF_CARDS = "nbk.told-of-cards"
    const val NBK_LET_GO_MISSING = "nbk.let-go-missing"
    const val NBK_NAME_CARD = "nbk.name-card"
    const val NBK_RECORD_CARD = "nbk.record-card"
    const val NBK_ADDRESS = "nbk.address"
    const val NBK_ADDRESS_NOTICE = "nbk.address-notice"
    const val NBK_ADDRESS_QR = "nbk.address-qr"
    const val NBK_USE_OLD_ADDRESS = "nbk.use-old-address"
    // Writing a note, its review, what became of it, a higher fee.
    const val NBK_SET_READERS = "nbk.set-readers"
    const val NBK_READERS = "nbk.readers"
    const val NBK_READERS_DETAIL = "nbk.readers-detail"
    const val NBK_ASK_FOR_CARD = "nbk.ask-for-card"
    const val NBK_NOTE_TEXT = "nbk.note-text"
    const val NBK_PASSWORD_ON = "nbk.password-on"
    const val NBK_PASSWORD_TEXT = "nbk.password-text"
    const val NBK_NOTE_PASSWORD = "nbk.note-password"
    const val NBK_NOTE_PASSWORD_AGAIN = "nbk.note-password-again"
    const val NBK_PASSWORD_COST = "nbk.password-cost"
    const val NBK_BRING_CARD = "nbk.bring-card"
    const val NBK_FEE_SPEED = "nbk.fee-speed"
    const val NBK_FEE_RATE = "nbk.fee-rate"
    const val NBK_ADD_CONTACT = "nbk.add-contact"
    const val NBK_ADD_ADDRESS = "nbk.add-address"
    const val NBK_REMOVE_RECIPIENT = "nbk.remove-recipient"
    const val NBK_RECIPIENT_SATS = "nbk.recipient-sats"
    const val NBK_COST = "nbk.cost"
    const val NBK_REVIEW_NOTE = "nbk.review-note"
    const val NBK_REFUSED = "nbk.refused"
    const val NBK_CHANGE_FEE = "nbk.change-fee"
    const val NBK_GO_BACK = "nbk.go-back"
    const val NBK_QUESTION = "nbk.question"
    const val NBK_WHAT = "nbk.what"
    const val NBK_REVIEW_TEXT = "nbk.review-text"
    const val NBK_FIRST_NOTE = "nbk.first-note"
    const val NBK_STAYS = "nbk.stays"
    const val NBK_DETAILS = "nbk.details"
    const val NBK_SEND = "nbk.send"
    const val NBK_SENDING = "nbk.sending"
    // The own contact card, and the contacts.
    const val NBK_CARD_NOTICE = "nbk.card-notice"
    const val NBK_CARD_QR = "nbk.card-qr"
    const val NBK_NOT_A_PHRASE = "nbk.not-a-phrase"
    const val NBK_CONTACTS_SEE = "nbk.contacts-see"
    const val NBK_ARRIVES = "nbk.arrives"
    const val NBK_SENDER_PROOF = "nbk.sender-proof"
    const val NBK_COMPARED = "nbk.compared"
    const val NBK_STOPPED = "nbk.stopped"
    const val NBK_CARD_SETTINGS = "nbk.card-settings"
    const val NBK_SAVE_CARD_FILE = "nbk.save-card-file"
    const val NBK_RECEIVED_SATS = "nbk.received-sats"
    const val NBK_MOVE_RECEIVED = "nbk.move-received"
    const val NBK_CARD_NAME = "nbk.card-name"
    const val NBK_REVIEW_CARD = "nbk.review-card"
    const val NBK_SEND_STEP = "nbk.send-step"
    const val NBK_ADD_CONTACT_CARD = "nbk.add-contact-card"
    const val NBK_CARD_TEXT = "nbk.card-text"
    const val NBK_CARD_FILE = "nbk.card-file"
    const val NBK_CONTACT_NAME = "nbk.contact-name"
    const val NBK_OPEN_CONTACT = "nbk.open-contact"
    const val NBK_SAVE_CONTACT_NAME = "nbk.save-contact-name"
    const val NBK_REMOVE_CONTACT = "nbk.remove-contact"
    const val NBK_COMPARE_WORDS = "nbk.compare-words"
    const val NBK_WORDS_SAID = "nbk.words-said"
    const val NBK_WRITE_TO = "nbk.write-to"
    // One note: who it is from, what the owner says of that, and its password.
    const val NBK_SENDER = "nbk.sender"
    const val NBK_SENDER_TEXT = "nbk.sender-text"
    const val NBK_SENDER_ADDRESS = "nbk.sender-address"
    const val NBK_LOOK_AT_SENDER_CARD = "nbk.look-at-sender-card"
    const val NBK_PICK_SENDER = "nbk.pick-sender"
    const val NBK_MARK_VERIFIED = "nbk.mark-verified"
    const val NBK_UNMARK = "nbk.unmark"
    const val NBK_OPEN_WITH_PASSWORD = "nbk.open-with-password"
    // Closing a notebook, and the bitcoin of all of them.
    const val NBK_CLOSE_NOTEBOOK = "nbk.close-notebook"
    const val NBK_CLOSE_TO_ADDRESS = "nbk.close-to-address"
    const val NBK_CLOSE_ADDRESS = "nbk.close-address"
    const val NBK_REVIEW_CLOSE = "nbk.review-close"
    const val NBK_ALL_BITCOIN = "nbk.all-bitcoin"
    const val NBK_TOTAL = "nbk.total"
    fun nbkCloseTo(number: UInt): String = "nbk.close-to.$number"
    fun nbkBitcoinRow(number: UInt): String = "nbk.bitcoin-row.$number"
    fun nbkPick(contact: UInt): String = "nbk.pick.$contact"
    fun nbkRow(number: UInt): String = "nbk.row.$number"
    fun nbkNote(key: String): String = "nbk.note.$key"
    fun nbkNoteFrom(key: String): String = "nbk.note.$key.from"
    fun nbkWaiting(key: String): String = "nbk.waiting.$key"
    fun nbkLost(key: String): String = "nbk.lost.$key"
    fun nbkWaitsFor(n: Int): String = "nbk.waits-for.$n"
    fun nbkTo(key: String): String = "nbk.to.$key"
    fun nbkContact(contact: UInt): String = "nbk.contact.$contact"
    fun nbkWarning(n: Int): String = "nbk.warning.$n"
    fun nbkCostLine(n: Int): String = "nbk.cost-line.$n"
    fun nbkOutput(n: Int): String = "nbk.output.$n"
    fun nbkInput(n: Int): String = "nbk.input.$n"
    fun nbkAnswer(n: Int): String = "nbk.answer.$n"
    fun nbkWord(n: Int): String = "nbk.word.$n"
    fun nbkAdd(n: Int): String = "nbk.add.$n"

    /** Every constant above, for the identifier test. */
    val constants: List<String> = listOf(
        NAV_BACK, TERMS_ACCEPT, TAB_NOTES, TAB_WALLET, TAB_SETTINGS,
        DOOR_CREATE_DEVICE, DOOR_CREATE_DICE, DOOR_CREATE_WITH_SALT, MORE_OPTIONS, MORE_OPTIONS_MENU, CREATE_12, CREATE_18, DOOR_CREATE_DICE_MIXED,
        OWN_RANDOMNESS, RANDOMNESS_FIELD, SAVED_KEY_NOTICE, KEY_LOST_CARD, KEY_LOST_RESTORE, KEY_LOST_CREATE, KEY_LOST_CONFIRM,
        KEY_LOST_CONFIRM_CREATE, ENTROPY_DEVICE_ROW, ENTROPY_DICE_ROW, QUIZ_WORD_1, QUIZ_WORD_2, QUIZ_WORD_3,
        IMPORT_FEEDBACK, ACCOUNTS_SHOW_MORE, ACCOUNT_NAME_FIELD,
        SET_CLOUD_BACKUP, KEEP_CLOUD_BACKUP_OFF, REMOVE_OTHER_CLOUD_BACKUP, SET_SCREEN_LOCK, MODAL_ASK_GOOGLE_BACKUP, ANSWER_CLOUD_BACKUP_ASK,
        MODAL_REPLACE_GOOGLE_BACKUP, CONFIRM_REPLACE_CLOUD_BACKUP, MODAL_REMOVE_OTHER_GOOGLE_BACKUP, CONFIRM_REMOVE_OTHER_CLOUD_BACKUP,
        CANCEL_CLOUD_BACKUP_QUESTION, MODAL_RESTORE_FROM_BACKUP, RESTORE_ACCOUNT_FIELD, RESTORE_REFUSED, CONFIRM_RESTORE, CANCEL_RESTORE,
        DOOR_CREATE, DOOR_IMPORT, RESTORE_SAVED_KEY, STATUS, PICK_ENTROPY_SOURCE,
        DICE_COUNT, DICE_ONLY_SWITCH, DICE_FINGERPRINT, DICE_WARNING, DICE_UNDO, DICE_CONTINUE, DICE_CLEAR, OPEN_DICE_CLEAR_CONFIRM,
        BACKUP_WORDS, BACKUP_CONTINUE, REGENERATE_WORDS, COPY_TEXT, QUIZ_PROMPT, QUIZ_ANSWER, QUIZ_SUBMIT,
        IMPORT_FIELD, IMPORT_CONFIRM, IMPORT_PASTE, IMPORT_SCAN, IMPORT_FILE, ACCOUNTS_PAGE,
        MODAL_DICE_CLEAR_CONFIRM, MODAL_IMPORT_QUESTION, IMPORT_QUESTION_ACCEPT, IMPORT_QUESTION_CANCEL, MODAL_TOAST, MODAL_TOAST_TEXT,
        OPEN_NOTEBOOK, CREATE_NOTEBOOK, NB_RENAME_START, NB_ARCHIVE, OPEN_ACTIVITY, REFRESH, REFRESH_NOTEBOOKS, SYNC_BUSY_TOAST,
        HOME_NOTEBOOK_TITLE, HOME_ADDRESS, HOME_BALANCE, COMPOSE_OPEN, OPEN_NOTE, OPEN_NOTE_WEB_URL, TOGGLE_SENDER, FROM_CHIP, SHOW_ONLY_SENDERS, PUBLISHED_NOTICE,
        NOTE_DETAIL, NOTE_STATUS, NOTE_TXID, NOTE_REPLY, NOTE_REPLY_ALL, NOTE_OPEN_WEB, NOTE_PASSPHRASE, NOTE_UNLOCK,
        ACT_BUMP_OPEN, ACT_RETRY, ACT_EXPLORER, COPY_VALUE, PUBLIC_KEY_VALUE,
        MODAL_NB_RENAME, MODAL_NB_RENAME_FIELD, NB_RENAME_SAVE, NB_RENAME_CANCEL, MODAL_BUMP, MODAL_BUMP_RATE, ACT_BUMP_CONFIRM, MODAL_QR_ZOOM, SENDER_SHEET,
        OPEN_ACCOUNT_PICKER, REVEAL_PUBLIC, REVEAL_PRIVATE, OPEN_PQ_KEYS, OPEN_CONTACTS, OPEN_INFO, OPEN_SOURCE, OPEN_RESET_CONFIRM, KEY_STORAGE, SETTINGS_NETWORK,
        SET_NETWORK, SET_NODE_PRESET, NODE_ADDRESS_FIELD, NODE_USER_FIELD, NODE_PASS_FIELD, NODE_HEALTH, NODE_HEALTH_CAVEAT, SET_NODE_CORE_CREDS,
        SET_NODE_CORE_SAVE_CREDS, SET_NODE_ADDRESS, SET_NODE_ELECTRUM_ADDRESS, SET_NODE_CUSTOM, SET_EXPLORER_PRESET, SET_EXPLORER_CUSTOM,
        SET_CHUNK, SET_LOCKTIME, SET_COMPOSE_DEFAULT_VISIBILITY, SET_COMPOSE_DEFAULT_FEE, SET_COMPOSE_DEFAULT_GIFT,
        SET_COMPOSE_DEFAULT_PAYFROM, SET_COMPOSE_DEFAULT_COINS, SET_COMPOSE_DEFAULT_PQ_MLKEM, SET_BLOCK_SCREENSHOTS, SET_ASK_TO_UNLOCK,
        PICK_CONTACT, CONTACT_SCAN, CONFIRM_REMOVE, START_RENAME,
        MODAL_RESET_CONFIRM, RESET_IDENTITY, MODAL_RENAME_ADDRESS, MODAL_RENAME_ADDRESS_FIELD, SAVE_RENAME, CANCEL_RENAME,
        CONTACT_PQ_SET, CONTACT_PQ_REMOVE, CONTACT_PQ_FILE, MODAL_CONFIRM_REMOVE, REMOVE_CONTACT, CANCEL_REMOVE,
        COMPOSE_TEXT, COMPOSE_RECIPIENT, COMPOSE_PASSPHRASE, ADD_RECIPIENT, REMOVE_CHIP, CARD_TOGGLE, CARD_ROW, COMPOSE_RESET, COMPOSE_EDIT_DEFAULTS, COMPOSE_CHANGE_FEE, COMPOSE_LARGER_PIECES, COMPOSE_ADD_FUNDS,
        COMPOSE_SEND, COMPOSE_SEND_SPENDING, COMPOSE_SEND_MIXED, FUND_BUILD, OPEN_FUNDING, OPEN_FUNDING_SCREEN, OPEN_CHANGE, SET_VISIBILITY, SET_FEE_TIER,
        SET_FEE_RATE, SET_GIFT, SET_PASSPHRASE_ENABLED, GENERATE_PASSPHRASE, COPY_PASSPHRASE, SET_PW_COST, SET_MLKEM, SHEET_DONE, SET_PAY_FROM,
        CHANGE_ADDRESS_FIELD, CHANGE_PICK, CONFIRM_BROADCAST, CONFIRM_SUMMARY, MODAL_OVERSIZE, OVERSIZE_BUMP, PAYFROM_EXPAND, TOGGLE_COIN,
        SET_COIN_STRATEGY, FUNDING_REFRESH,
        COINS_SUMMARY, CONSOLIDATE_WALLET_OPEN, SPENDING_CONSOLIDATE_OPEN, SPENDING_SCAN_DEEP, REFRESH_COINS, SET_COINS_SEGMENT,
        SWEEP_OPEN, SWEEP_SEND, SET_SWEEP_TIER, SWEEP_RATE_FIELD, SET_SWEEP_LOCKTIME, TOGGLE_SWEEP_FUND_EXTERNAL,
        FUNDING_ADD, FUNDING_REMOVE, FUNDING_REFRESH_WALLET, FUNDING_RENAME, FUNDING_DESCRIPTOR_FIELD, FUNDING_FILE, FUNDING_SAVE,
        MODAL_FUND_RENAME, MODAL_FUND_RENAME_FIELD, FUND_RENAME_SAVE, FUND_RENAME_CANCEL,
        PSBT_BASE64, PSBT_SAVE, PSBT_GOTO_IMPORT, PSBT_COPY, PSBT_LOADED, PSBT_IMPORT_FILE, PSBT_IMPORT_FIELD,
        MODAL_SCANNING, SCAN_HINT, CANCEL_SCAN, CHANGE_SCAN, FUNDING_SCAN, PSBT_IMPORT_SCAN,
        PRIVATE_KEY_VALUE, PRIVATE_KEY_QR, PRIVATE_KEY_COPY, PRIVATE_KEY_SEEDQR_TOGGLE,
        PQ_FINGERPRINT, PQ_COPY_PUBLIC, PQ_ADVANCED_TOGGLE, PQ_MY_KEY, PQ_IMPORTED_COPY_PUBLIC, PQ_EXTRA_FIELD, PQ_GENERATE,
        PQ_IMPORT_FIELD, PQ_IMPORT_PASTE, PQ_IMPORT_FILE, PQ_IMPORT_SUBMIT, PQ_ERROR, MODAL_PQ_REPLACE, PQ_REPLACE_CONFIRM, PQ_REPLACE_CANCEL,
        PQ_OPEN_BACKUP, MODAL_PQ_BACKUP, PQ_BACKUP_COPY, PQ_OPEN_EXPORT, MODAL_PQ_EXPORT, PQ_EXPORT_REVEAL, MODAL_PQ_EXPORTED,
        PQ_EXPORTED_QR, PQ_EXPORTED_COPY, PQ_EXPORTED_DONE, PQ_REMOVE_KEY, PQ_REMOVE_DIALOG, PQ_REMOVE_CONFIRM, PQ_REMOVE_CANCEL,
        NBK_REFRESH_LIST, NBK_REFRESH, NBK_UNLOCK, NBK_OPEN, NBK_CREATE, NBK_RENAME,
        NBK_ARCHIVE, NBK_LOOK_FURTHER, NBK_NEW_REASON, NBK_STATUS, NBK_BITCOIN, NBK_ADD_BITCOIN,
        NBK_SEARCH_AGAIN, NBK_WRITE_NOTE, NBK_OWN_CARD, NBK_OPEN_NOTE, NBK_ABOUT_SENDER, NBK_GIVE_UP,
        NBK_SEND_AGAIN, NBK_FASTER, NBK_TOLD_OF_LOST, NBK_TOLD_OF_CARDS, NBK_LET_GO_MISSING, NBK_NAME_CARD,
        NBK_RECORD_CARD, NBK_ADDRESS, NBK_ADDRESS_NOTICE, NBK_ADDRESS_QR, NBK_USE_OLD_ADDRESS,
        NBK_SET_READERS, NBK_READERS, NBK_READERS_DETAIL, NBK_ASK_FOR_CARD, NBK_NOTE_TEXT, NBK_PASSWORD_ON,
        NBK_PASSWORD_TEXT, NBK_NOTE_PASSWORD, NBK_NOTE_PASSWORD_AGAIN, NBK_PASSWORD_COST, NBK_BRING_CARD, NBK_FEE_SPEED,
        NBK_FEE_RATE, NBK_ADD_CONTACT, NBK_ADD_ADDRESS, NBK_REMOVE_RECIPIENT, NBK_RECIPIENT_SATS, NBK_COST,
        NBK_REVIEW_NOTE, NBK_REFUSED, NBK_CHANGE_FEE, NBK_GO_BACK, NBK_QUESTION, NBK_WHAT, NBK_REVIEW_TEXT, NBK_FIRST_NOTE,
        NBK_STAYS, NBK_DETAILS, NBK_SEND, NBK_SENDING,
        NBK_CARD_NOTICE, NBK_CARD_QR, NBK_NOT_A_PHRASE, NBK_CONTACTS_SEE, NBK_ARRIVES, NBK_SENDER_PROOF, NBK_COMPARED,
        NBK_STOPPED, NBK_CARD_SETTINGS, NBK_SAVE_CARD_FILE, NBK_RECEIVED_SATS, NBK_MOVE_RECEIVED, NBK_CARD_NAME, NBK_REVIEW_CARD, NBK_SEND_STEP, NBK_ADD_CONTACT_CARD,
        NBK_CARD_TEXT, NBK_CARD_FILE, NBK_CONTACT_NAME, NBK_OPEN_CONTACT, NBK_SAVE_CONTACT_NAME, NBK_REMOVE_CONTACT, NBK_COMPARE_WORDS,
        NBK_WORDS_SAID, NBK_WRITE_TO,
        NBK_SENDER, NBK_SENDER_TEXT, NBK_SENDER_ADDRESS, NBK_LOOK_AT_SENDER_CARD, NBK_PICK_SENDER, NBK_MARK_VERIFIED, NBK_UNMARK,
        NBK_OPEN_WITH_PASSWORD, NBK_ABOUT_SENDER_BUTTON, NBK_PASSWORD_ERROR,
        NBK_CLOSE_NOTEBOOK, NBK_CLOSE_TO_ADDRESS, NBK_CLOSE_ADDRESS, NBK_REVIEW_CLOSE, NBK_ALL_BITCOIN, NBK_TOTAL,
    )
}
