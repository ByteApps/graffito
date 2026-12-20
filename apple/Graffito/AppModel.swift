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
    /// data folder and the installed app's Keychain key. Nothing runs; the app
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

    /// The opt-in that lets a DEBUG build without test switches run for real, on
    /// the separate `Graffito-Debug` folder (the Keychain is still shared).
    static let debugRealSwitch = "GRAFFITO_DEBUG_REAL"

    #if DEBUG
    static let isDebugBuild = true
    #else
    static let isDebugBuild = false
    #endif

    /// Decides what the process runs.
    ///
    /// - A hooks-off (store) bridge runs the real app with no overrides, unless
    ///   it is a test host: a RELEASE build on the standard data directory.
    /// - A DEBUG build with no test switch never opens the user's real data:
    ///   it stops (`.debugGuarded`) unless `GRAFFITO_DEBUG_REAL=1` opts in, and
    ///   then runs on the separate `Graffito-Debug` folder. A hermetic hooks
    ///   launch (memory keychain + `APP_DATA_DIR`) is unaffected.
    /// - A hooks bridge runs a fixture when asked, and the real app only when
    ///   the environment is hermetic: `GRAFFITO_KEYCHAIN_MEMORY=1` (no keychain
    ///   access at all) and an explicit `APP_DATA_DIR`. Anything else falls back
    ///   to a fixture, so a hand-started test build can never open the real
    ///   store or keychain.
    static func mode(environment: [String: String], arguments: [String], hooksEnabled: Bool,
                     home: String = NSHomeDirectory(), debugBuild: Bool = isDebugBuild) -> LaunchMode {
        if let name = fixtureName(environment: environment, arguments: arguments, hooksEnabled: hooksEnabled) {
            return .fixture(name)
        }
        let hosted = environment["XCTestConfigurationFilePath"] != nil
        if !hooksEnabled {
            let switches = ["GRAFFITO_FIXTURE", "GRAFFITO_KEYCHAIN_MEMORY", "APP_DATA_DIR", "APP_NETWORK"]
            if switches.contains(where: { environment[$0] != nil }) || arguments.contains("-GRAFFITO_FIXTURE") { return .refused }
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

/// Contract 5's conflict rule for one text field, as a value type. The UI sends
/// each edit and keeps the values the shell has not yet confirmed; when the
/// shell reports its value (`changed`), a value in that list is an ECHO of an
/// edit (older echoes are dropped, nothing on screen changes, the cursor stays),
/// and anything else is a genuine rewrite by the shell, which wins.
struct FieldSync {
    private(set) var pending: [String] = []
    static let limit = 64

    mutating func sent(_ value: String) {
        pending.append(value)
        if pending.count > Self.limit { pending.removeFirst(pending.count - Self.limit) }
    }

    enum Outcome: Equatable { case echo, rewrite }

    /// What the shell holds now. `.echo` leaves the field alone.
    mutating func shell(_ value: String) -> Outcome {
        if let i = pending.firstIndex(of: value) {
            pending.removeFirst(i + 1)   // this and everything older is confirmed
            return .echo
        }
        pending.removeAll()   // a rewrite supersedes whatever was in flight
        return .rewrite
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
        route = app.route()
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
            Task { @MainActor in self?.refresh(sections) }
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

    /// Bumped on every shell publish. Welcome's busy state resets on it.
    private(set) var publishCount = 0

    /// Test-only: show Welcome in its busy state ("Opening…", buttons disabled).
    /// Honoured with test hooks only.
    static var previewBusy: Bool {
        testHooksEnabled() && ProcessInfo.processInfo.environment["GRAFFITO_PREVIEW_BUSY"] == "1"
    }

    /// Test-only: show the saved-key row of the welcome screen without a saved
    /// key (no fixture has one). Honoured with test hooks only.
    static var previewSavedKey: Bool {
        testHooksEnabled() && ProcessInfo.processInfo.environment["GRAFFITO_PREVIEW_SAVED_KEY"] == "1"
    }

    /// Test-only: open the system save dialog at launch with a fixed probe
    /// payload, so a test can look at the app's temporary directories while
    /// the dialog is up and after it closes. Honoured with test hooks only.
    static var previewExport: Bool {
        testHooksEnabled() && ProcessInfo.processInfo.environment["GRAFFITO_PREVIEW_EXPORT"] == "1"
    }

    private static func launch() -> AppModel {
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
            return real(config: AppConfig(dataDir: dataDir, network: network, blockScreenshotsDefault: false))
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
                guard let e = attemptStart(config) else { starting = false; return }
                last = e
                guard case GraffitoError.AlreadyRunning = e else { break }
            }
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
            Task { @MainActor in self?.refresh(sections) }
        }
        listener = bridge
        real.subscribe(listener: bridge)
        watchTermination()
    }

    /// The live camera is used only by a real app that is alive, and never
    /// under a test host (a fixture or a unit test must not raise a permission
    /// prompt).
    var cameraAllowed: Bool {
        isReal && failure == nil && !stopped
            && ProcessInfo.processInfo.environment["XCTestConfigurationFilePath"] == nil
    }

    // MARK: sections

    /// Re-pulls the named sections, then re-reads the text fields they own.
    func refresh(_ sections: [ViewSection]) {
        guard !stopped else { return }
        // Counts every answer the shell publishes (the views carry no revision
        // of their own); a screen waiting on an action re-enables on it.
        publishCount &+= 1
        for s in sections {
            switch s {
            case .ui: pullUi()
            case .info: info = app.info()
            case .terms: terms = app.terms()
            case .onboarding: onboarding = app.onboarding()
            case .dice: dice = app.dice()
            case .backupWords: backupWords = app.backupWords(); adopt(.entropySalt)
            case .quiz: quiz = app.quiz(); adopt(.quizAnswer)
            case .importKey: importKey = app.importKey(); adopt(.importText)
            case .accountPicker: accountPicker = app.accountPicker(); adopt(.nbCreateName)
            case .modals: modals = app.modals()
            case .failed: markFailed()
            default: break
            }
        }
        if !app.isAlive() { markFailed() }
    }

    private func markFailed() {
        if failure == nil { failure = "Graffito stopped unexpectedly. Close and reopen the app." }
    }

    private func pullUi() {
        let before = route
        ui = app.ui()
        route = app.route()
        if route != before { adoptAllTexts() }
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
        sync[field, default: FieldSync()].sent(value)
        cacheShellCopy(field, value)
        _ = app.setInput(input: Self.input(field, value))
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

    /// The shell's value wins unless it is an echo of something this field sent.
    private func adopt(_ field: TextInput) {
        let shell = shellValue(field)
        if texts[field] == nil { texts[field] = shell; return }
        switch sync[field, default: FieldSync()].shell(shell) {
        case .rewrite: texts[field] = shell
        case .echo:
            // The shell still holds an older echo: keep the cached copy at what
            // is on screen so a re-read of the cache cannot go backwards.
            if shell != texts[field] { cacheShellCopy(field, texts[field] ?? shell) }
        }
    }

    func adoptAllTexts() { for f in TextInput.allCases { adopt(f) } }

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
        app.dispatch(action: action)
        dispatchCount += 1
    }

    /// A screen that shows key material: the window is capture-proof while it
    /// is up (the Slint app's `secure-screen`, app.slint).
    static func isSecure(_ route: Route) -> Bool { route == .backupWords || route == .privateKeys }
    var secureScreen: Bool { Self.isSecure(route) }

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
        if now { WindowSecureScreen.shared.set(on: true) }
        else { DispatchQueue.main.async { if !self.secureScreen { WindowSecureScreen.shared.set(on: false) } } }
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
    func loadFixture(_ name: String) throws {
        guard fixtureName != nil else { throw NotInFixtureMode() }
        try app.loadFixture(name: name)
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
        WindowSecureScreen.shared.set(on: false)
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
