import SwiftUI

/// First run, built to the approved mockup's Welcome board: app tile, name,
/// one line, then the actions. "Continue with saved key" is the primary action
/// when the shell reports a saved key, otherwise "Create a new key" is; "I
/// already have a key" is the bordered secondary; "More options" is a text
/// button opening a native Menu (12 or 18 words, dice rolls, own randomness).
///
/// Every create path is ONE action (`doorCreateDevice`, `doorCreateDice`,
/// `doorCreateWithSalt`), so the entropy-source screen is never reached.
struct OnboardingScreen: View {
    let model: AppModel
    @Environment(\.isWideLayout) private var wide
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var ownRandomnessOpen = false
    @State private var randomness = ""

    private var saved: Bool { model.onboarding.savedKeyPresent }

    private var deviceName: String {
        #if os(macOS)
        "Mac"
        #else
        UIDevice.current.userInterfaceIdiom == .pad ? "iPad" : "iPhone"
        #endif
    }

    /// A create was sent: the buttons stay off until the route changes or an
    /// error arrives (no timer; a second tap can never start a second key).
    @State private var pending = false

    var body: some View {
        GeometryReader { geo in
            ScrollView {
                VStack(spacing: 12) {
                    Spacer(minLength: 8)
                    header
                    Spacer(minLength: 24)
                    StatusLine(model: model)
                    actions
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 16)
                .frame(maxWidth: wide ? 380 : 520)
                .frame(maxWidth: .infinity, minHeight: geo.size.height)
            }
            .scrollBounceBehavior(.basedOnSize)
        }
        .background(background)
        #if os(iOS)
        .navigationBarHidden(true)
        #endif
        .alert("Add your own randomness", isPresented: $ownRandomnessOpen) {
            TextField("Type anything", text: $randomness)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
            Button("Cancel", role: .cancel) { randomness = ""; model.edit(.entropySalt, "") }
            Button("Create key") { createWithRandomness() }
                .disabled(randomness.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        } message: {
            Text("Type anything: random words, dice rolls, keyboard mashing. It's mixed with this \(deviceName)'s own randomness, so it can only make your key stronger.")
        }
        // A menu item only exists while its menu is open; the Mac driver taps
        // these ids through the same functions the items call.
        .driverAction("onboarding.create-12") { create(12) }
        .driverAction("onboarding.create-18") { create(18) }
        .driverAction("onboarding.create-dice") { createWithDice() }
        .driverAction("onboarding.own-randomness") { ownRandomnessOpen = true }
        .onChange(of: model.route) { _, _ in pending = false }
        .onChange(of: model.ui.status) { _, _ in pending = false }
        .onChange(of: model.failure) { _, _ in pending = false }
        .onChange(of: model.loadSerial) { _, _ in pending = false }
        .onChange(of: ownRandomnessOpen) { _, open in model.promptSecure = open }
        .screenRoot(.onboarding, readout: model.testReadout)
    }

    private var background: Color {
        #if os(iOS)
        Color(.systemBackground)
        #else
        Color(nsColor: .windowBackgroundColor)
        #endif
    }

    private var header: some View {
        VStack(spacing: 8) {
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
        }
    }

    @ViewBuilder
    private var actions: some View {
        VStack(spacing: 10) {
            if saved {
                Label("A saved key was found on this \(deviceName).", systemImage: "key")
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .multilineTextAlignment(.center)
                    .frame(maxWidth: .infinity)
                    .accessibilityIdentifier("onboarding.saved-key-notice")
                    .driverText("A saved key was found on this \(deviceName).")
                wideButton("Continue with saved key", id: "onboarding.restore-saved-key", prominent: true) {
                    model.dispatch(.onboarding(.restoreSavedKey))
                }
                wideButton("Create a new key", id: "onboarding.door-create-device", prominent: false, creates: true) {
                    create(24)
                }
            } else {
                wideButton("Create a new key", id: "onboarding.door-create-device", prominent: true, creates: true) {
                    create(24)
                }
            }
            wideButton("I already have a key", id: "onboarding.door-import", prominent: false) {
                model.dispatch(.onboarding(.doorImport))
            }
            moreOptions
        }
    }

    @ViewBuilder
    private func wideButton(_ title: String, id: String, prominent: Bool, creates: Bool = false,
                            action: @escaping () -> Void) -> some View {
        if prominent {
            Button(action: action) { Text(title).frame(maxWidth: .infinity) }
                .primaryButton()
                .keyboardShortcut(.defaultAction)
                .disabled(creates && pending)
                .driverID(id)
        } else {
            Button(action: action) { Text(title).frame(maxWidth: .infinity) }
                .secondaryButton()
                .disabled(creates && pending)
                .driverID(id)
        }
    }

    private var moreOptions: some View {
        Menu {
            Button("Create with 12 words") { create(12) }
                .disabled(pending)
                .accessibilityIdentifier("onboarding.create-12")
            Button("Create with 18 words") { create(18) }
                .disabled(pending)
                .accessibilityIdentifier("onboarding.create-18")
            Button("Create with dice rolls…") { createWithDice() }
                .disabled(pending)
                .accessibilityIdentifier("onboarding.create-dice")
            Button("Add your own randomness…") { ownRandomnessOpen = true }
                .disabled(pending)
                .accessibilityIdentifier("onboarding.own-randomness")
        } label: {
            Text("More options").frame(minHeight: 44)
        }
        #if os(macOS)
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        #endif
        .foregroundStyle(Color.accentColor)
        .accessibilityIdentifier("onboarding.more-options")
        .driverID("onboarding.more-options")
        .accessibilityHint("Other ways to create a key")
    }

    private func create(_ words: Int32) {
        guard !pending else { return }
        pending = true
        model.dispatch(.onboarding(.doorCreateDevice(words)))
    }
    private func createWithDice() {
        guard !pending else { return }
        pending = true
        model.dispatch(.onboarding(.doorCreateDice(24)))
    }

    /// The salt goes first, through the secret input; then ONE action creates
    /// the key (the salt is never an action payload).
    private func createWithRandomness() {
        guard !pending else { return }
        pending = true
        model.edit(.entropySalt, randomness)
        model.dispatch(.onboarding(.doorCreateWithSalt(24)))
        randomness = ""
    }
}
