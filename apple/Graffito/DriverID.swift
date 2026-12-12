import SwiftUI

extension View {
    /// Sets the accessibility identifier. In macOS Debug builds it also records
    /// the view's frame for the in-process test driver (a fallback to walking
    /// the accessibility tree); everywhere else it is only the identifier.
    func driverID(_ id: String, value: String? = nil) -> some View {
        #if os(macOS) && DEBUG
        return accessibilityIdentifier(id).background(
            GeometryReader { proxy in
                let frame = proxy.frame(in: .global)
                Color.clear
                    .onAppear { DriverRegistry.record(id, frame: frame, value: value) }
                    .onChange(of: frame) { _, new in DriverRegistry.record(id, frame: new, value: value) }
                    .onChange(of: value) { _, new in DriverRegistry.record(id, frame: frame, value: new) }
            }
        )
        #else
        return accessibilityIdentifier(id)
        #endif
    }
}

extension View {
    /// Marks the root of a screen: id `screen.<route>`, children stay
    /// accessible. In fixture mode the accessibility value carries the
    /// read-out (route and dispatched actions) for UI tests.
    func screenRoot(_ route: Route, readout: String?) -> some View {
        accessibilityElement(children: .contain)
            .accessibilityValue(readout ?? "")
            .driverID(route.screenID, value: readout)
    }
}

extension View {
    /// Test aid: in macOS Debug builds, publishes this view's text to the
    /// driver's `texts` command (SwiftUI does not expose its accessibility
    /// tree in-process, and texts have no ids). Nothing elsewhere.
    @ViewBuilder
    func driverText(_ text: String) -> some View {
        #if os(macOS) && DEBUG
        self.onAppear { DriverRegistry.texts.insert(text) }
            .onChange(of: text) { _, new in DriverRegistry.texts.insert(new) }
        #else
        self
        #endif
    }
}

extension View {
    /// Test aid: when the macOS driver is active the window is never key, so
    /// controls would render in their inactive (grey) look in screenshots.
    /// This draws them as if active. No effect elsewhere.
    @ViewBuilder
    func driverActiveLook() -> some View {
        #if os(macOS) && DEBUG
        if ProcessInfo.processInfo.environment["GRAFFITO_DRIVER_SOCKET"] != nil {
            self.environment(\.controlActiveState, .key)
        } else { self }
        #else
        self
        #endif
    }
}
