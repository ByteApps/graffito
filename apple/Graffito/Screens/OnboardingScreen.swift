import SwiftUI

/// First run, built to the approved mockup's Welcome board: app tile, name,
/// one line, then (bottom) the saved-key row when the shell reports one, the
/// primary "Create my key", the secondary "I already have a key" and a "More
/// options" disclosure holding "12 or 18 words" and "Roll dice for your key".
/// Every button sends the shell's existing action; "Roll dice" is
/// doorCreate(24) followed by pickEntropySource("dice"), so the entropy
/// screen is skipped on that path and still reached by 12/18 words.
struct OnboardingScreen: View {
    let model: AppModel
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var moreOpen = false

    private var saved: Bool { model.onboarding.savedKeyPresent }

    private var deviceName: String {
        #if os(macOS)
        "Mac"
        #else
        UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
        #endif
    }

    var body: some View {
        ScrollView {
            VStack(spacing: 12) {
                Spacer(minLength: 24)
                Image(systemName: "square.and.pencil")
                    .font(.system(size: 48, weight: .regular))
                    .foregroundStyle(.white)
                    .frame(width: 96, height: 96)
                    .background(Color.bitcoinOrange, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
                    .accessibilityHidden(true)
                Text("Graffito")
                    .font(.largeTitle.bold())
                    .padding(.top, 8)
                    .accessibilityAddTraits(.isHeader)
                    .driverText("Graffito")
                Text("Write notes that live on Bitcoin.")
                    .font(.body)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .driverText("Write notes that live on Bitcoin.")
                StatusLine(model: model)
                // At the accessibility sizes the buttons would cover most of
                // the screen, so they scroll with the page instead.
                if typeSize.isAccessibilitySize { actions.padding(.top, 12) }
            }
            .padding()
            .readableColumn(520)
        }
        .modifier(PinnedActions(pinned: !typeSize.isAccessibilitySize) { actions })
        #if os(iOS)
        .navigationBarHidden(true)
        #endif
        .screenRoot(.onboarding, readout: model.testReadout)
    }

    @ViewBuilder
    private var actions: some View {
        VStack(spacing: 10) {
            if saved { savedKeyRow }
            Button { model.dispatch(.onboarding(.doorCreate(24))) } label: {
                Text("Create my key").frame(maxWidth: .infinity)
            }
            .primaryButton()
            .driverID("onboarding.door-create")
            Button { model.dispatch(.onboarding(.doorImport)) } label: {
                Text("I already have a key").frame(maxWidth: .infinity, minHeight: 32)
            }
            .secondaryButton()
            .controlSize(.large)
            .driverID("onboarding.door-import")
            DisclosureGroup("More options", isExpanded: $moreOpen) {
                VStack(spacing: 0) {
                    Menu {
                        Button("12 words") { model.dispatch(.onboarding(.doorCreate(12))) }
                        Button("18 words") { model.dispatch(.onboarding(.doorCreate(18))) }
                    } label: {
                        Text("12 or 18 words").frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    }
                    Button {
                        model.dispatch(.onboarding(.doorCreate(24)))
                        model.dispatch(.entropySource(.pickEntropySource("dice")))
                    } label: {
                        Text("Roll dice for your key").frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    }
                }
                .tint(.primary)
            }
            .tint(.primary)
            .frame(minHeight: 44)
        }
    }

    /// The mockup's saved-key row: a quiet card, key glyph, one line, "Use it".
    private var savedKeyRow: some View {
        HStack(spacing: 12) {
            Image(systemName: "key").foregroundStyle(.secondary).accessibilityHidden(true)
            Text("A saved key was found on this \(deviceName)")
                .font(.subheadline)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button("Use it") { model.dispatch(.onboarding(.restoreSavedKey)) }
                .fontWeight(.semibold)
                .frame(minHeight: 44)
                .driverID("onboarding.restore-saved-key")
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 6)
        .background(.quaternary, in: RoundedRectangle(cornerRadius: 18, style: .continuous))
    }
}
