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
            Label(title, systemImage: "chevron.backward")
                #if os(iOS)
                .labelStyle(.iconOnly)
                .font(.title3.weight(.semibold))
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
                #endif
        }
        #if os(macOS)
        .frame(minWidth: 44, minHeight: 44)
        #endif
        .driverID("ui.nav-back")
    }
}
