import SwiftUI

/// First run, built to the approved mockup's Welcome board: app tile, name,
/// one line, then (bottom) the saved-key row when the shell reports one, the
/// primary "Create my key", the secondary "I already have a key" and a "More
/// options" disclosure holding "12 or 18 words" and "Roll dice for your key".
/// Every button sends the shell's existing action; "Roll dice" is
/// doorCreate(24) followed by pickEntropySource("dice"), so the entropy
/// screen is skipped on that path and still reached by 12/18 words.
///
/// While the shell reports that a create would replace a saved wallet
/// (`onboarding.createReplacesSaved`: a saved key was found, the boot check
/// has not answered yet, or key-lost), every create first asks to confirm,
/// with the shell's title and warning; the confirm sends
/// `createAcknowledgeReplace`, then the create (the shell refuses a create
/// without it).
struct OnboardingScreen: View {
    let model: AppModel
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var moreOpen = false
    /// A create waiting for the replace confirmation (nil: no alert).
    @State private var pendingCreate: (() -> Void)?
    /// A create tapped before the boot check of the saved wallet answered
    /// (`createGuardPending`): held, then confirmed only if a saved wallet is
    /// really there, else run as tapped.
    @State private var heldCreate: (() -> Void)?

    /// Every create path goes through here.
    private func guardCreate(_ create: @escaping () -> Void) {
        if model.onboarding.createGuardPending {
            heldCreate = create
        } else if model.onboarding.createReplacesSaved {
            pendingCreate = create
        } else {
            create()
        }
    }

    private func releaseHeldCreate() {
        guard let held = heldCreate, !model.onboarding.createGuardPending else { return }
        heldCreate = nil
        if model.onboarding.createReplacesSaved { pendingCreate = held } else { held() }
    }

    private var saved: Bool { model.onboarding.savedKeyPresent || AppModel.previewSavedKey }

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
                    .background(Color.accentColor, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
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
        .onChange(of: model.onboarding.createGuardPending) { releaseHeldCreate() }
        .alert(
            model.onboarding.createReplaceTitle.isEmpty ? "Replace the saved wallet?" : model.onboarding.createReplaceTitle,
            isPresented: Binding(get: { pendingCreate != nil }, set: { if !$0 { pendingCreate = nil } })
        ) {
            Button("Create a new key", role: .destructive) {
                let create = pendingCreate
                pendingCreate = nil
                model.dispatch(.onboarding(.createAcknowledgeReplace))
                create?()
            }
            Button("Cancel", role: .cancel) { pendingCreate = nil }
        } message: {
            Text(model.onboarding.createReplaceWarning)
        }
    }

    @ViewBuilder
    private var actions: some View {
        VStack(spacing: 10) {
            if saved { savedKeyRow }
            Button { guardCreate { model.dispatch(.onboarding(.doorCreate(24))) } } label: {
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
                        Button("12 words") { guardCreate { model.dispatch(.onboarding(.doorCreate(12))) } }
                        Button("18 words") { guardCreate { model.dispatch(.onboarding(.doorCreate(18))) } }
                    } label: {
                        Text("12 or 18 words").frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    }
                    Button {
                        guardCreate {
                            model.dispatch(.onboarding(.doorCreate(24)))
                            model.dispatch(.entropySource(.pickEntropySource("dice")))
                        }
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

    /// The mockup's saved-key row, as a native grouped box with a labelled
    /// row: key glyph and one line on the leading side, "Use it" trailing.
    private var savedKeyRow: some View {
        GroupBox {
            let useIt = Button { model.dispatch(.onboarding(.restoreSavedKey)) } label: {
                Text("Use it").fontWeight(.semibold).frame(minHeight: 44)
            }
            .contentShape(Rectangle())
            .driverID("onboarding.restore-saved-key")
            // At the accessibility sizes the line needs the full width, so
            // the button drops below it instead of squeezing the text.
            let layout = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(alignment: .leading, spacing: 8))
                                                      : AnyLayout(HStackLayout(spacing: 12))
            layout {
                Label("A saved key was found on this \(deviceName)", systemImage: "key")
                    .font(.subheadline)
                if !typeSize.isAccessibilitySize { Spacer(minLength: 0) }
                useIt
            }
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }
}
