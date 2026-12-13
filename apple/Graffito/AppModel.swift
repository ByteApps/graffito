import Foundation
import Observation

/// The bridge contract this app was written against
/// (docs/plans/native-ui-contracts.md). Compared with the library's at start-up.
let expectedContractVersion: UInt32 = 1

/// Fails fast when the linked library speaks another contract version.
func assertContractVersion() {
    precondition(
        contractVersion() == expectedContractVersion,
        "bridge contract \(contractVersion()), app expects \(expectedContractVersion)")
}

/// How this process runs the shell.
enum LaunchMode: Equatable {
    /// A fixture of invented data (test hooks only).
    case fixture(String)
    /// The real state machine on `dataDir`; `network` overrides the saved one
    /// (test hooks only).
    case real(dataDir: String, network: String?)
    /// A test host that has neither a fixture nor a hermetic environment: runs
    /// nothing real. (The unit tests are hosted in the app; a launch there must
    /// never reach the production data directory or keychain.)
    case inert
    /// Test switches were given (a fixture, the in-memory keychain, a data
    /// directory, a network) to a bridge WITHOUT test hooks, which would ignore
    /// them and run the real app on the real keychain and data directory.
    /// Nothing runs; the app shows why.
    case refused
    /// A DEBUG build was started with no test switch: it would open the real
    /// data folder and keychain of the installed app. Nothing runs; the app
    /// says how to start it safely.
    case debugGuarded
}

/// Launch switches that only a test-hooks bridge honours. A normal launch (the
/// hooks-off library) ignores all of them.
enum LaunchConfig {
    /// The fixture to start on: `GRAFFITO_FIXTURE=<name>` in the environment or
    /// `-GRAFFITO_FIXTURE <name>` on the command line. nil unless test hooks
    /// are enabled (the same gate as the Mac driver server and the in-memory
    /// keychain).
    static func fixtureName(environment: [String: String], arguments: [String], hooksEnabled: Bool) -> String? {
        guard hooksEnabled else { return nil }
        if let v = environment["GRAFFITO_FIXTURE"], !v.isEmpty { return v }
        if let i = arguments.firstIndex(of: "-GRAFFITO_FIXTURE"), i + 1 < arguments.count { return arguments[i + 1] }
        return nil
    }

    /// Every switch that only a test-hooks bridge honours, or that points a run
    /// away from the user's real key and data. None of them ever runs against
    /// real data: a bridge without hooks refuses them all, and a hooks bridge
    /// runs the real shell only on a hermetic environment (see `mode`).
    static let testSwitches = [
        "GRAFFITO_FIXTURE", "GRAFFITO_KEYCHAIN_MEMORY", "APP_DATA_DIR", "APP_NETWORK", "APP_KEY",
        "APP_TEST_SHOW_WORDS", "GRAFFITO_DRIVER_SOCKET", "GRAFFITO_DRIVER_SHOTS", "GRAFFITO_RUN_ID",
        "GRAFFITO_PREVIEW_SAVED_KEY", "GRAFFITO_PREVIEW_EXPORT", "GRAFFITO_PREVIEW_ENTROPY",
    ]

    /// The opt-in that lets a DEBUG build without test switches open a real
    /// data folder (a separate one, see `DataDirectory.debug`).
    static let debugRealSwitch = "GRAFFITO_DEBUG_REAL"

    #if DEBUG
    static let isDebugBuild = true
    #else
    static let isDebugBuild = false
    #endif

    /// Decides what the process runs.
    ///
    /// - A hooks-off (store) bridge in a RELEASE build always runs the real app
    ///   on the standard data directory with no overrides, unless it is a test
    ///   host.
    /// - A DEBUG build with no test switch never opens the user's real folder:
    ///   it stops and says so (`.debugGuarded`), unless `GRAFFITO_DEBUG_REAL=1`
    ///   opts in, and then it runs on the separate `Graffito-Debug` folder.
    /// - A hooks bridge runs a fixture when asked, and the real app only when
    ///   the environment is hermetic: `GRAFFITO_KEYCHAIN_MEMORY=1` (no keychain
    ///   access at all) and an explicit `APP_DATA_DIR`. Anything else falls back
    ///   to a fixture, so a hand-started test build can never open the real
    ///   store or keychain (this covers the driver, preview, APP_KEY and
    ///   show-words switches too).
    static func mode(environment: [String: String], arguments: [String], hooksEnabled: Bool,
                     home: String = NSHomeDirectory(), debugBuild: Bool = isDebugBuild) -> LaunchMode {
        if let name = fixtureName(environment: environment, arguments: arguments, hooksEnabled: hooksEnabled) {
            return .fixture(name)
        }
        let hosted = environment["XCTestConfigurationFilePath"] != nil
        if !hooksEnabled {
            if testSwitches.contains(where: { environment[$0] != nil }) || arguments.contains("-GRAFFITO_FIXTURE") { return .refused }
        }
        if hooksEnabled {
            if environment["GRAFFITO_KEYCHAIN_MEMORY"] == "1", let dir = environment["APP_DATA_DIR"], !dir.isEmpty {
                let net = environment["APP_NETWORK"].flatMap { $0.isEmpty ? nil : $0 }
                return .real(dataDir: dir, network: net)
            }
            return .fixture("onboarding")
        }
        if hosted { return .inert }
        if debugBuild {
            guard environment[debugRealSwitch] == "1" else { return .debugGuarded }
            return .real(dataDir: DataDirectory.debug(home: home), network: nil)
        }
        return .real(dataDir: DataDirectory.standard(home: home), network: nil)
    }
}

struct NotInFixtureMode: Error {}

/// The fields the user types into that the shell also holds (Contract 5,
/// "UI-written inputs"). Each is sent as a `ViewInput`; on `changed` for its
/// section the model re-reads the shell's value.
enum TextInput: CaseIterable {
    case importText, quizAnswer, entropySalt, nbCreateName
}

/// Contract 5's input sequence for one text field, as a value type.
///
/// `set_input` returns the input's sequence number; the shell counts every
/// input it has processed (`inputs_applied()`) and every snapshot carries that
/// count. So on a `changed` for the field's section, with `applied` read
/// BEFORE the section getters: a snapshot taken under a count below the
/// field's last sent number predates the user's latest edit and its value is
/// ignored; otherwise it is authoritative and the field adopts the shell's
/// value whenever it differs from what is shown (this is what makes a rewrite
/// to a value the user typed earlier, such as "", visible).
struct FieldSync {
    /// The number `set_input` returned for the field's latest edit (0 = none).
    private(set) var lastSent: UInt64 = 0

    mutating func sent(_ number: UInt64) {
        // 0 means nothing was queued (a dead app): there is nothing to wait for.
        if number > lastSent { lastSent = number }
    }

    enum Outcome: Equatable { case stale, keep, adopt }

    /// What to do with the shell's value `shell` when `shown` is on screen and
    /// the snapshot was taken after the shell had processed `applied` inputs.
    func decide(applied: UInt64, shell: String, shown: String) -> Outcome {
        if applied < lastSent { return .stale }
        return shell == shown ? .keep : .adopt
    }
}

/// Bridges the Rust-owned app to SwiftUI. Owns one `GraffitoApp`. Rust calls
/// the listener from its own thread; the model hops to the main actor and
/// re-pulls only the sections that changed. Screens read value-type views
/// below and send `dispatch(_:)` / `edit(_:_:)`.
@MainActor @Observable
final class AppModel {
    /// The app this process runs; built once, on first use.
    static let shared = AppModel.launch()
    /// File dialogs requested by the shell, shown by the root view.
    static let files = FileBroker()

    /// The shell's current screen. Navigation containers derive their stack
    /// from this and send back/nav actions; they keep no stack of their own.
    private(set) var route: Route
    private(set) var ui: UiView
    private(set) var info: InfoView
    private(set) var terms: TermsView
    private(set) var onboarding: OnboardingView
    private(set) var dice: DiceView
    private(set) var backupWords: BackupWordsView
    private(set) var quiz: QuizView
    private(set) var importKey: ImportKeyView
    private(set) var accountPicker: AccountPickerView
    private(set) var modals: ModalsView
    /// What the text fields show (see `TextInput`).
    private(set) var texts: [TextInput: String] = [:]
    /// Every route the model has shown, in order (a test aid: a create path
    /// that must never show the entropy-source screen is checked against it).
    private(set) var routeTrace: [Route] = []
    /// The last dice rolls this model sent (most recent last, at most 12): the
    /// "Last rolls" line. Kept only while the dice screen is in use; the shell
    /// keeps the rolls themselves and never shows them.
    private(set) var recentRolls: [Int] = []
    /// Set when the shell reported `ViewSection.failed` or `isAlive()` is false.
    private(set) var failure: String?
    /// Bumped by `dispatch`/`edit`; lets the fixture read-out follow the logs.
    private(set) var dispatchCount = 0
    /// The fixture this app serves, nil in a real launch.
    let fixtureName: String?
    let version = bridgeVersion()

    @ObservationIgnored private var app: GraffitoApp
    @ObservationIgnored private var listener: AppListener?
    @ObservationIgnored private var sync: [TextInput: FieldSync] = [:]
    @ObservationIgnored private var lastSecure = false
    @ObservationIgnored private var stopped = false
    /// The platform host a real app was built with (kept alive with the app).
    @ObservationIgnored private var host: PlatformHost?

    /// Wraps an app. `fixtureName` is set for fixture apps; `isReal` apps tell
    /// the shell about secure-screen changes.
    init(app: GraffitoApp, fixtureName: String? = nil, isReal: Bool = false, host: PlatformHost? = nil) {
        assertContractVersion()
        self.app = app
        self.fixtureName = fixtureName
        self.isReal = isReal
        self.host = host
        let first = app.route()
        route = first
        routeTrace = [first]
        ui = app.ui()
        info = app.info()
        terms = app.terms()
        onboarding = app.onboarding()
        dice = app.dice()
        backupWords = app.backupWords()
        quiz = app.quiz()
        importKey = app.importKey()
        accountPicker = app.accountPicker()
        modals = app.modals()
        adoptAllTexts()
        let bridge = ModelListener { [weak self] sections in
            // Read on the main actor, and once more right after: the shell's own
            // write to a field (a cleared answer, a pasted text) is then
            // acknowledged by a read made after the driver had recorded it
            // (`inputsApplied()` first, as every read does).
            Task { @MainActor in
                self?.refresh(sections)
                Task { @MainActor in self?.refresh(sections) }
            }
        }
        listener = bridge
        // Real mode replays every non-default section to a late subscriber.
        app.subscribe(listener: bridge)
        if isReal { watchTermination() }
        syncSecureScreen()
    }
    @ObservationIgnored private(set) var isReal: Bool
    /// Where a real start that failed can be tried again (nil otherwise).
    @ObservationIgnored private var startConfig: AppConfig?
    @ObservationIgnored private var starting = false
    /// True while the failure is one a Retry can fix (the previous session of
    /// this process was still shutting down, or the library refused to start).
    private(set) var canRetry = false

    /// Test-only: open the system save dialog at launch with a fixed probe
    /// payload, so a test can look at the app's temporary directories while
    /// the dialog is up and after it closes. Honoured with test hooks only.
    static var previewExport: Bool {
        testHooksEnabled() && ProcessInfo.processInfo.environment["GRAFFITO_PREVIEW_EXPORT"] == "1"
    }

    private static func launch() -> AppModel {
        // Leftover export copies from a run that was killed mid-save.
        ExportSpool.sweep()
        let env = ProcessInfo.processInfo.environment
        let mode = LaunchConfig.mode(
            environment: env, arguments: ProcessInfo.processInfo.arguments, hooksEnabled: testHooksEnabled())
        switch mode {
        case .fixture(let name):
            do {
                return try AppModel(app: GraffitoApp.newFixture(name: name), fixtureName: name)
            } catch {
                fatalError("unknown fixture \(name): \(error)")
            }
        case .inert:
            return AppModel(app: GraffitoApp())
        case .refused:
            let m = AppModel(app: GraffitoApp())
            m.failure = "Test launch refused: this build has test hooks off, so the fixture, in-memory keychain and data-directory switches would be ignored and the real app would run."
            return m
        case .debugGuarded:
            let m = AppModel(app: GraffitoApp())
            m.failure = "This Debug build will not open your real key and data. Start it with test hooks and GRAFFITO_KEYCHAIN_MEMORY=1 plus APP_DATA_DIR=<folder>, or set \(LaunchConfig.debugRealSwitch)=1 to use the separate Graffito-Debug folder (it still shares the Keychain with the installed app)."
            return m
        case .real(let dataDir, let network):
            return real(config: AppConfig(dataDir: dataDir, network: network))
        }
    }

    /// A model that starts the real shell on `config` (see `startReal`).
    static func real(config: AppConfig) -> AppModel {
        let m = AppModel(app: GraffitoApp())
        m.startConfig = config
        m.startReal()
        return m
    }

    /// Starts (or restarts) the real shell. `AlreadyRunning` means the app of a
    /// previous session in this process is still shutting down (Contract 5): it
    /// is retried for a bounded time (50 x 100 ms) before the error state, with a
    /// Retry button, is shown. Two start attempts never run at once.
    func startReal() {
        guard let config = startConfig, !starting, !isReal, !stopped else { return }
        starting = true
        canRetry = false
        failure = nil
        // The first attempt is synchronous so a normal launch never shows an
        // intermediate state.
        guard let first = attemptStart(config) else { starting = false; return }
        guard case GraffitoError.AlreadyRunning = first else { return giveUp(first) }
        failure = "Graffito is starting\u{2026}"
        Task { @MainActor in
            var last = first
            for _ in 0..<50 {
                try? await Task.sleep(for: .milliseconds(100))
                // shutdown() ends the retries: nothing starts after it.
                guard !stopped, !Task.isCancelled else { starting = false; return }
                guard let e = attemptStart(config) else { starting = false; return }
                last = e
                guard case GraffitoError.AlreadyRunning = e else { break }
            }
            guard !stopped else { starting = false; return }
            giveUp(last)
        }
    }

    /// nil = started.
    private func attemptStart(_ config: AppConfig) -> Error? {
        let host = ApplePlatformHost(files: Self.files)
        do {
            attach(try GraffitoApp.newReal(config: config, host: host), host: host)
            return nil
        } catch {
            return error
        }
    }

    private func giveUp(_ error: Error) {
        starting = false
        failure = "Graffito could not start: \(error)"
        canRetry = true
    }

    /// Replaces the placeholder app with a running real one.
    private func attach(_ real: GraffitoApp, host: PlatformHost) {
        app = real
        self.host = host
        isReal = true
        failure = nil
        canRetry = false
        pullEverything()
        let bridge = ModelListener { [weak self] sections in
            // Read on the main actor, and once more right after: the shell's own
            // write to a field (a cleared answer, a pasted text) is then
            // acknowledged by a read made after the driver had recorded it
            // (`inputsApplied()` first, as every read does).
            Task { @MainActor in
                self?.refresh(sections)
                Task { @MainActor in self?.refresh(sections) }
            }
        }
        listener = bridge
        real.subscribe(listener: bridge)
        watchTermination()
    }

    /// The live camera is used only by a real app that is alive, and never in a
    /// test launch: not with a test-hooks bridge (a fixture, the in-memory
    /// keychain, the UI tests) and not under a test host, so nothing under test
    /// raises a camera permission prompt.
    var cameraAllowed: Bool {
        isReal && failure == nil && !stopped && !testHooksEnabled()
            && ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil
    }

    // MARK: sections

    /// Re-pulls the named sections, then re-reads the text fields they own.
    func refresh(_ sections: [ViewSection]) {
        guard !stopped else { return }
        // Contract 5, "Input sequence": the counter is read FIRST, then the
        // section getters, so a publish in between can only make the views
        // newer than the counter, never older.
        let applied = app.inputsApplied()
        for s in sections {
            switch s {
            case .ui: pullUi()
            case .info: info = app.info()
            case .terms: terms = app.terms()
            case .onboarding: onboarding = app.onboarding()
            case .dice: dice = app.dice()
            case .backupWords: backupWords = app.backupWords(); adopt(.entropySalt, applied: applied)
            case .quiz: receive(quiz: app.quiz(), applied: applied)
            case .importKey: receive(importKey: app.importKey(), applied: applied)
            case .accountPicker: accountPicker = app.accountPicker(); adopt(.nbCreateName, applied: applied)
            case .modals: modals = app.modals()
            case .failed: markFailed()
            default: break
            }
        }
        if !app.isAlive() { markFailed() }
    }

    /// A quiz snapshot taken after the shell had processed `applied` inputs.
    func receive(quiz view: QuizView, applied: UInt64) {
        quiz = view
        adopt(.quizAnswer, applied: applied)
    }

    /// An import snapshot taken after the shell had processed `applied` inputs.
    func receive(importKey view: ImportKeyView, applied: UInt64) {
        importKey = view
        adopt(.importText, applied: applied)
    }

    private func markFailed() {
        if failure == nil { failure = "Graffito stopped unexpectedly. Close and reopen the app." }
    }

    private func pullUi() {
        let before = route
        ui = app.ui()
        if recentRolls.count > Int(ui.diceCount) { recentRolls = Array(recentRolls.suffix(Int(ui.diceCount))) }
        route = app.route()
        if route != before { routeTrace.append(route); adoptAllTexts() }
        syncSecureScreen()
    }

    private func pullEverything() {
        pullUi()
        info = app.info()
        terms = app.terms()
        onboarding = app.onboarding()
        dice = app.dice()
        backupWords = app.backupWords()
        quiz = app.quiz()
        importKey = app.importKey()
        accountPicker = app.accountPicker()
        modals = app.modals()
        adoptAllTexts()
    }

    // MARK: text inputs (Contract 5, "Inputs vs shell writes")

    func text(_ field: TextInput) -> String { texts[field] ?? "" }

    /// The user changed a field: show it, send it as the matching `ViewInput`
    /// (and, for the import field, the `ImportChanged` action the Slint
    /// `edited` callback sends), and remember what was sent.
    func edit(_ field: TextInput, _ value: String) {
        guard !stopped else { return }
        texts[field] = value
        cacheShellCopy(field, value)
        sync[field, default: FieldSync()].sent(app.setInput(input: Self.input(field, value)))
        dispatchCount += 1
        if field == .importText { app.dispatch(action: .importKey(.importChanged(Secret(revealing: value)))) }
    }

    static func input(_ field: TextInput, _ value: String) -> ViewInput {
        switch field {
        case .importText: .importText(Secret(revealing: value))
        case .quizAnswer: .quizAnswer(Secret(revealing: value))
        case .entropySalt: .entropySalt(Secret(revealing: value))
        case .nbCreateName: .nbCreateName(value)
        }
    }

    /// Keeps the cached section view in step with what this model sent, so a
    /// later re-read of the cache (a route change) never restores an older value.
    private func cacheShellCopy(_ field: TextInput, _ value: String) {
        switch field {
        case .importText: importKey.importText = Secret(revealing: value)
        case .quizAnswer: quiz.quizAnswer = Secret(revealing: value)
        case .entropySalt: backupWords.entropySalt = Secret(revealing: value)
        case .nbCreateName: accountPicker.nbCreateName = value
        }
    }

    private func shellValue(_ field: TextInput) -> String {
        switch field {
        case .importText: importKey.importText.reveal()
        case .quizAnswer: quiz.quizAnswer.reveal()
        case .entropySalt: backupWords.entropySalt.reveal()
        case .nbCreateName: accountPicker.nbCreateName
        }
    }

    /// Applies Contract 5's input sequence to one field (see `FieldSync`): a
    /// snapshot older than the field's last edit is ignored, a newer one wins.
    func adopt(_ field: TextInput, applied: UInt64) {
        let shell = shellValue(field)
        guard let shown = texts[field] else { texts[field] = shell; return }
        switch sync[field, default: FieldSync()].decide(applied: applied, shell: shell, shown: shown) {
        case .adopt: texts[field] = shell
        case .keep: break
        case .stale:
            // The cached view still holds an older value: keep the cache at what
            // is on screen so a later re-read of it cannot go backwards.
            cacheShellCopy(field, shown)
        }
    }

    /// Re-reads every field from the cached section views (a route change).
    func adoptAllTexts() {
        let applied = app.inputsApplied()
        for f in TextInput.allCases { adopt(f, applied: applied) }
    }

    /// UI-written flags that are not text (disclosure state).
    func setAdvancedExpanded(_ on: Bool) {
        guard !stopped else { return }
        _ = app.setInput(input: .advancedExpanded(on))
        dispatchCount += 1
        backupWords = app.backupWords()
    }

    // MARK: actions

    func dispatch(_ action: Action) {
        guard !stopped else { return }
        trackRolls(action)
        app.dispatch(action: action)
        dispatchCount += 1
    }

    /// Keeps `recentRolls` in step with what is sent to the shell.
    private func trackRolls(_ action: Action) {
        switch action {
        case .ui(.diceRoll(let n)):
            recentRolls.append(Int(n))
            if recentRolls.count > 12 { recentRolls.removeFirst(recentRolls.count - 12) }
        case .dice(.diceUndo): if !recentRolls.isEmpty { recentRolls.removeLast() }
        case .ui(.diceClear), .dice(.diceContinue), .onboarding(.doorImport),
             .onboarding(.doorCreateDevice), .onboarding(.doorCreateWithSalt): recentRolls = []
        default: break
        }
    }

    /// A screen that shows or takes key material: the window is capture-proof
    /// while it is up (the Slint app's `secure-screen` for the recovery phrase
    /// and the private keys, and the same treatment for the import field and
    /// the backup check, which hold the phrase as it is typed).
    static func isSecure(_ route: Route) -> Bool {
        route == .backupWords || route == .privateKeys || route == .importKey || route == .quiz || route == .dice
    }
    /// A prompt over a screen that is not secure by itself (the own-randomness
    /// field) holds key material as well.
    var promptSecure = false {
        didSet { if promptSecure != oldValue { syncSecureScreen() } }
    }
    var secureScreen: Bool { Self.isSecure(route) || promptSecure }

    /// Real mode only (a fixture would log the extra action): tells the shell,
    /// which asks the host, when a secret screen comes or goes.
    private func syncSecureScreen() {
        let now = secureScreen
        guard now != lastSecure else { return }
        lastSecure = now
        // First source: set from the route itself, on the main thread, before
        // the secret screen's first frame. Capture protection goes on at once
        // and comes off only on the next turn of the run loop, after the
        // secret content has left the window.
        // The block comes off only after the secret view has left the window
        // and a frame without it was committed (`WindowSecureScreen`).
        WindowSecureScreen.shared.set(on: now)
        SecretInputPolicy.setActive(now)
        // Second source: the shell's callback (real mode only; a fixture would
        // log the extra action).
        if isReal { app.dispatch(action: .ui(.secureScreenChanged(now))) }
    }

    /// Bumped when a user pop (swipe or back button) did not move the shell.
    /// The iOS stacks read it, so they re-read the route and snap back.
    private(set) var navResync = 0

    /// A user pop from `route`: ask the shell to go back and, if it does not
    /// leave `route` (it decides, and may stay), force the stack to re-sync
    /// with the shell's route. The route reaches the model asynchronously (the
    /// listener hops to the main actor), so wait briefly for it.
    func userPopped(from route: Route) async {
        dispatch(.ui(.navBack))
        for _ in 0..<12 where self.route == route { try? await Task.sleep(nanoseconds: 25_000_000) }
        if self.route == route { navResync += 1 }
    }

    /// Fixture mode only: serve another fixture (the Mac driver's
    /// `load_fixture`). Re-pulls everything the screens read.
    /// Counts fixture loads (a screen's own transient state starts over).
    private(set) var loadSerial = 0

    func loadFixture(_ name: String) throws {
        guard fixtureName != nil else { throw NotInFixtureMode() }
        try app.loadFixture(name: name)
        loadSerial += 1
        pullEverything()
    }

    // MARK: teardown

    /// Stops the shell. Safe on the main thread (it only signals); idempotent.
    /// The app object is never released from a listener or host call.
    func shutdown() {
        guard !stopped else { return }
        // No action goes to the shell here (it would be dropped by the shutdown):
        // the capture block is cleared locally, and a file dialog still waiting
        // for an answer is answered "cancelled" so the shell thread can finish.
        #if os(macOS)
        WindowSecureScreen.releaseNow()
        #endif
        Self.files.cancelPending()
        stopped = true
        app.shutdown()
    }

    private func watchTermination() {
        #if os(macOS)
        let name = Notification.Name("NSApplicationWillTerminateNotification")
        #else
        let name = Notification.Name("UIApplicationWillTerminateNotification")
        #endif
        NotificationCenter.default.addObserver(forName: name, object: nil, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.shutdown() }
        }
    }

    // MARK: test read-out (fixture mode only)

    /// What the shell recorded as dispatched, as text.
    var dispatchedDescriptions: [String] { app.dispatched().map { "\($0)" } }
    /// The `ViewInput`s the shell recorded (fixture mode). Secret payloads
    /// print as `<redacted>`.
    var inputDescriptions: [String] { app.inputs().map { "\($0)" } }
    var recordedInputs: [ViewInput] { app.inputs() }

    /// "route=<slug>;dispatched=<a>|<b>;inputs=<i>|<j>", published as the
    /// accessibility value of the screen root in fixture mode so UI tests can
    /// read it. nil in a real launch.
    var testReadout: String? {
        guard fixtureName != nil else { return nil }
        _ = dispatchCount
        return "route=\(route.slug);dispatched=\(dispatchedDescriptions.joined(separator: "|"));inputs=\(inputDescriptions.joined(separator: "|"))"
    }
}

/// `AppListener` over a closure; called on Rust's thread.
private final class ModelListener: AppListener, @unchecked Sendable {
    private let onChange: @Sendable ([ViewSection]) -> Void
    init(_ onChange: @escaping @Sendable ([ViewSection]) -> Void) { self.onChange = onChange }
    func changed(sections: [ViewSection]) { onChange(sections) }
}
