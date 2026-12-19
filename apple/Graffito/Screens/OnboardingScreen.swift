import SwiftUI

/// First run, built to the approved mockup's Welcome board: app tile, name,
/// one line, then (bottom) the saved-key notice when the shell reports one,
/// the main action ("Continue with saved key" when a key was found, else
/// "Create a new key"), "Create a new key" as the secondary beside a saved
/// key, "I already have a key" and a "More options" disclosure holding
/// "12 or 18 words" and "Roll dice for your key". Create sends
/// doorCreateDevice(words) and dice sends doorCreateDice(24), as Android
/// does, so the entropy-source page is never reached from Welcome.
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
            model.onboarding.createReplaceTitle.isEmpty ? "Replace the saved key?" : model.onboarding.createReplaceTitle,
            isPresented: Binding(get: { pendingCreate != nil }, set: { if !$0 { pendingCreate = nil } })
        ) {
            Button("Replace key", role: .destructive) {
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
            if saved {
                savedKeyNotice
                Button { model.dispatch(.onboarding(.restoreSavedKey)) } label: {
                    Text("Continue with saved key").frame(maxWidth: .infinity)
                }
                .primaryButton()
                .driverID("onboarding.restore-saved-key")
                Button { guardCreate { model.dispatch(.onboarding(.doorCreateDevice(24))) } } label: {
                    Text("Create a new key").frame(maxWidth: .infinity, minHeight: 32)
                }
                .secondaryButton()
                .controlSize(.large)
                .driverID("onboarding.door-create-device")
            } else {
                Button { guardCreate { model.dispatch(.onboarding(.doorCreateDevice(24))) } } label: {
                    Text("Create a new key").frame(maxWidth: .infinity)
                }
                .primaryButton()
                .driverID("onboarding.door-create-device")
            }
            Button { model.dispatch(.onboarding(.doorImport)) } label: {
                Text("I already have a key").frame(maxWidth: .infinity, minHeight: 32)
            }
            .secondaryButton()
            .controlSize(.large)
            .driverID("onboarding.door-import")
            DisclosureGroup("More options", isExpanded: $moreOpen) {
                VStack(spacing: 0) {
                    Menu {
                        Button("12 words") { guardCreate { model.dispatch(.onboarding(.doorCreateDevice(12))) } }
                        Button("18 words") { guardCreate { model.dispatch(.onboarding(.doorCreateDevice(18))) } }
                    } label: {
                        Text("12 or 18 words").frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    }
                    Button {
                        guardCreate { model.dispatch(.onboarding(.doorCreateDice(24))) }
                    } label: {
                        Text("Roll dice for your key").frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    }
                    .driverID("onboarding.door-create-dice")
                }
                .tint(.primary)
            }
            .tint(.primary)
            .frame(minHeight: 44)
            .driverID("onboarding.more-options")
        }
    }

    /// The saved-key line: key glyph and one sentence. The action itself is
    /// the main button below it.
    private var savedKeyNotice: some View {
        Label("A saved key was found on this \(deviceName)", systemImage: "key")
            .font(.subheadline)
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
    }
}
