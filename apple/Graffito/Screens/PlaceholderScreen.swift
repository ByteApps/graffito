import SwiftUI

/// ONE generic stand-in for every screen not yet built natively. It shows the
/// route name and carries the `screen.<route>` id, so the 28-screen tour works
/// from day one.
struct PlaceholderScreen: View {
    let model: AppModel
    let route: Route
    var showsBack = false

    var body: some View {
        ContentUnavailableView {
            Label(route.placeholderTitle, systemImage: "hammer")
        } description: {
            Text("Not built natively yet.\nRoute: \(route.slug)")
        }
        .navigationTitle(route.placeholderTitle)
        .screenChrome(model: model, showsBack: showsBack)
        .screenRoot(route, readout: model.testReadout)
    }
}

extension View {
    /// Back button placement for the screens outside the onboarding flow: the
    /// iOS navigation bar (an id-carrying 44 pt glass back button), or a bar in
    /// the content on macOS. The onboarding steps and the account picker use the
    /// navigation stack's own standard back button instead.
    @ViewBuilder
    func screenChrome(model: AppModel, showsBack: Bool) -> some View {
        #if os(iOS)
        self.navigationBarBackButtonHidden(true)
            .toolbar {
                if showsBack {
                    ToolbarItem(placement: .topBarLeading) { BackButton(model: model) }
                        .sharedBackgroundVisibility(.hidden)
                }
            }
        #else
        VStack(spacing: 0) {
            if showsBack {
                HStack { BackButton(model: model); Spacer() }
                    .padding(.horizontal, 8)
                Divider()
            }
            self
        }
        #endif
    }
}
