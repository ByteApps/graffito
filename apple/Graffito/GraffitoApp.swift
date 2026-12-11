import SwiftUI

@main
struct GraffitoMain: App {
    @State private var model = AppModel()

    init() {
        #if os(macOS) && DEBUG
        DriverServer.startIfConfigured()
        #endif
    }

    var body: some Scene {
        WindowGroup {
            ContentView(model: model)
        }
    }
}
