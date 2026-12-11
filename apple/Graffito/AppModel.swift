import Foundation
import Observation

/// Bridges the Rust-owned app to SwiftUI. Rust calls `changed()` from its own
/// thread; the model hops to the main actor and pulls a fresh snapshot.
@Observable
final class AppModel: AppListener, @unchecked Sendable {
    private let app = GraffitoApp()
    private(set) var demo: DemoView
    let version = bridgeVersion()

    init() {
        demo = app.demo()
        app.subscribe(listener: self)
    }

    func changed() {
        Task { @MainActor in
            self.demo = self.app.demo()
        }
    }

    func increment() { app.dispatch(action: .increment) }
    func setText(_ text: String) { app.dispatch(action: .setText(text: text)) }
}
