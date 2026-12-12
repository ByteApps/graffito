import SwiftUI

@main
struct GraffitoMain: App {
    @State private var model = AppModel.shared

    init() {
        #if os(macOS) && DEBUG
        DriverServer.startIfConfigured()
        #endif
    }

    var body: some Scene {
        mainWindow
        #if os(macOS)
        Settings { MacSettingsView(model: model) }
        #endif
    }

    private var mainWindow: some Scene {
        #if os(macOS)
        WindowGroup { RootView(model: model) }.defaultSize(width: 1000, height: 680)
        #else
        WindowGroup { RootView(model: model) }
        #endif
    }
}
