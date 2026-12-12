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

/// Bridges the Rust-owned app to SwiftUI. Rust calls `changed()` from its own
/// thread; the model hops to the main actor and pulls a fresh snapshot.
@Observable
final class AppModel: DemoListener, @unchecked Sendable {
    private let app: GraffitoApp
    private(set) var demo: DemoView
    let version = bridgeVersion()

    init() {
        assertContractVersion()
        app = GraffitoApp()
        demo = app.demo()
        app.subscribeDemo(listener: self)
    }

    func changed() {
        Task { @MainActor in
            self.demo = self.app.demo()
        }
    }

    func increment() { app.dispatchDemo(action: .increment) }
    func setText(_ text: String) { app.dispatchDemo(action: .setText(text: text)) }
}
