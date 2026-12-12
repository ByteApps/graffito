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

    /// Test-only: show the terms screen in its first-run accept mode, which no
    /// fixture sets (see the contract request in apple/README.md). Honoured in
    /// fixture mode only.
    static func forceTermsAcceptMode(environment: [String: String], fixture: String?) -> Bool {
        fixture != nil && environment["GRAFFITO_TERMS_ACCEPT_MODE"] == "1"
    }
}

struct NotInFixtureMode: Error {}

/// Bridges the Rust-owned app to SwiftUI. Owns one `GraffitoApp`. Rust calls
/// the listener from its own thread; the model hops to the main actor and
/// re-pulls only the sections that changed. Screens read the value-type views
/// below and send `dispatch(_:)`.
@MainActor @Observable
final class AppModel {
    /// The app this process runs; built once, on first use.
    static let shared = AppModel.launch()

    /// The shell's current screen. Navigation containers derive their stack
    /// from this and send back/nav actions; they keep no stack of their own.
    private(set) var route: Route
    private(set) var ui: UiView
    private(set) var info: InfoView
    private(set) var terms: TermsView
    /// Bumped by `dispatch`; lets the fixture read-out follow the dispatch log.
    private(set) var dispatchCount = 0
    /// The fixture this app serves, nil in a normal launch.
    let fixtureName: String?
    let version = bridgeVersion()

    @ObservationIgnored private let app: GraffitoApp
    @ObservationIgnored private let forceTermsAcceptMode: Bool
    @ObservationIgnored private var listener: AppListener?

    init(app: GraffitoApp, fixtureName: String? = nil, forceTermsAcceptMode: Bool = false) {
        assertContractVersion()
        self.app = app
        self.fixtureName = fixtureName
        self.forceTermsAcceptMode = forceTermsAcceptMode
        route = app.route()
        var u = app.ui()
        if forceTermsAcceptMode { u.termsAcceptMode = true }
        ui = u
        info = app.info()
        terms = app.terms()
        let bridge = ModelListener { [weak self] sections in
            Task { @MainActor in self?.refresh(sections) }
        }
        listener = bridge
        app.subscribe(listener: bridge)
    }

    private static func launch() -> AppModel {
        let env = ProcessInfo.processInfo.environment
        let name = LaunchConfig.fixtureName(
            environment: env, arguments: ProcessInfo.processInfo.arguments, hooksEnabled: testHooksEnabled())
        guard let name else { return AppModel(app: GraffitoApp()) }
        do {
            return try AppModel(
                app: GraffitoApp.newFixture(name: name), fixtureName: name,
                forceTermsAcceptMode: LaunchConfig.forceTermsAcceptMode(environment: env, fixture: name))
        } catch {
            fatalError("unknown fixture \(name): \(error)")
        }
    }

    /// Re-pulls the named sections. Wave 0 reads `ui` (route, terms accept
    /// mode), `info` and `terms`; the other sections have no native screen yet.
    func refresh(_ sections: [ViewSection]) {
        for s in sections {
            switch s {
            case .ui: pullUi()
            case .info: info = app.info()
            case .terms: terms = app.terms()
            default: break
            }
        }
    }

    private func pullUi() {
        var u = app.ui()
        if forceTermsAcceptMode { u.termsAcceptMode = true }
        ui = u
        route = app.route()
    }

    func dispatch(_ action: Action) {
        app.dispatch(action: action)
        dispatchCount += 1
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
        pullUi()
        info = app.info()
        terms = app.terms()
    }

    // MARK: test read-out (fixture mode only)

    /// What the shell recorded as dispatched, as text.
    var dispatchedDescriptions: [String] { app.dispatched().map { "\($0)" } }

    /// "route=<slug>;dispatched=<a>|<b>", published as the accessibility value
    /// of the screen root in fixture mode so UI tests can read it. nil in a
    /// normal launch.
    var testReadout: String? {
        guard fixtureName != nil else { return nil }
        _ = dispatchCount
        return "route=\(route.slug);dispatched=\(dispatchedDescriptions.joined(separator: "|"))"
    }
}

/// `AppListener` over a closure; called on Rust's thread.
private final class ModelListener: AppListener, @unchecked Sendable {
    private let onChange: @Sendable ([ViewSection]) -> Void
    init(_ onChange: @escaping @Sendable ([ViewSection]) -> Void) { self.onChange = onChange }
    func changed(sections: [ViewSection]) { onChange(sections) }
}
