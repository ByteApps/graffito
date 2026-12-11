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
