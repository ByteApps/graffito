import SwiftUI

extension View {
    /// Sets the accessibility identifier. In macOS Debug builds it also records
    /// the view's frame for the in-process test driver (a fallback to walking
    /// the accessibility tree); everywhere else it is only the identifier.
    ///
    /// `variant` tells apart several controls that send the same action with
    /// different arguments (the entropy source rows): the identifier stays the
    /// generated one, and the Mac driver registers it as `<id>|<variant>`.
    func driverID(_ id: String, value: String? = nil, variant: String? = nil) -> some View {
        #if os(macOS) && DEBUG
        let key = variant.map { "\(id)|\($0)" } ?? id
        return accessibilityIdentifier(id).background(DriverIDProbe(id: key, value: value).id(key))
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
        self.background(DriverTextProbe(text: text))
        #else
        self
        #endif
    }
}

extension View {
    /// Test aid: registers `action` as what a driver "tap" on `id` does when the
    /// control itself cannot be clicked (a menu item, which only exists while
    /// its NSMenu is open and whose tracking loop would block the driver).
    /// macOS Debug builds only; the closure runs exactly what the item does.
    @ViewBuilder
    func driverAction(_ id: String, _ action: @escaping () -> Void) -> some View {
        #if os(macOS) && DEBUG
        self.background(DriverActionProbe(id: id, action: action))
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
        if testHooksEnabled(), ProcessInfo.processInfo.environment["GRAFFITO_DRIVER_SOCKET"] != nil {
            self.environment(\.controlActiveState, .key)
        } else { self }
        #else
        self
        #endif
    }
}

#if os(macOS) && DEBUG
/// Records the view's frame while it is on screen and forgets it when it
/// leaves, so the driver never reports an id that is gone.
private struct DriverIDProbe: View {
    let id: String
    let value: String?
    @State private var owner = UUID()
    var body: some View {
        GeometryReader { proxy in
            let frame = proxy.frame(in: .global)
            Color.clear
                .onAppear { DriverRegistry.record(id, owner: owner, frame: frame, value: value) }
                .onChange(of: frame) { _, new in DriverRegistry.record(id, owner: owner, frame: new, value: value) }
                .onChange(of: value) { _, new in DriverRegistry.record(id, owner: owner, frame: frame, value: new) }
                .onDisappear { DriverRegistry.remove(id, owner: owner) }
        }
    }
}

/// Keeps a virtual tap handler registered while the view is on screen.
private struct DriverActionProbe: View {
    let id: String
    let action: () -> Void
    @State private var owner = UUID()
    var body: some View {
        Color.clear
            .onAppear { DriverRegistry.actions[id] = (owner, action) }
            .onDisappear { if DriverRegistry.actions[id]?.owner == owner { DriverRegistry.actions[id] = nil } }
    }
}

/// Counts the text as shown while the view is on screen.
private struct DriverTextProbe: View {
    let text: String
    @State private var shown: String?
    var body: some View {
        Color.clear
            .onAppear { DriverRegistry.addText(text); shown = text }
            .onChange(of: text) { old, new in
                DriverRegistry.removeText(old); DriverRegistry.addText(new); shown = new
            }
            .onDisappear { if let t = shown { DriverRegistry.removeText(t); shown = nil } }
    }
}
#endif

extension View {
    /// An id for one of a list: `template` is a generated id with `<n>` (for
    /// example "dice.face.<n>"), replaced by `n`. The tests check each template
    /// against `accessibilityIds()`.
    func driverRowID(_ template: String, _ n: Int, value: String? = nil) -> some View {
        driverID(template.replacingOccurrences(of: "<n>", with: "\(n)"), value: value)
    }
}
