import SwiftUI

/// The shell's back action. Every pushed screen sends it from here (and the
/// iOS interactive pop gesture sends it through the stack binding).
struct BackButton: View {
    let model: AppModel
    var title = "Back"

    var body: some View {
        Button {
            model.dispatch(.ui(.navBack))
        } label: {
            #if os(iOS)
            // The toolbar sizes its own glass capsule at 36 pt, so the bar's
            // background is hidden (see `screenChrome`) and this draws a 44 pt
            // glass circle instead.
            Image(systemName: "chevron.backward")
                .font(.title3.weight(.semibold))
                .frame(width: 44, height: 44)
                .glassEffect(.regular.interactive(), in: Circle())
                .contentShape(Circle())
            #else
            Label(title, systemImage: "chevron.backward")
            #endif
        }
        #if os(iOS)
        .buttonStyle(.plain)
        .accessibilityLabel(title)
        #else
        .frame(minWidth: 44, minHeight: 44)
        #endif
        .driverID("ui.nav-back")
    }
}
