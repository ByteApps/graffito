import SwiftUI

/// First run, built to the approved mockup's Welcome board: app tile, name,
/// one line, then (bottom) the saved-key notice when the shell reports one,
/// the main action ("Continue with saved key" when a key was found, else
/// "Create a new key"), "Create a new key" as the secondary beside a saved
/// key, "I already have a key" and a "More options" disclosure holding
/// "Create with 12 words", "Create with 18 words" and "Create with dice rolls…". Create sends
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
    @Environment(\.verticalSizeClass) private var verticalSizeClass
    /// A create or Continue was sent and the shell has not left Welcome yet:
    /// every create and Continue is disabled, as on Android. It ends only on
    /// the action's own answer (see `WelcomeBusy`), never on a timer or an
    /// unrelated publish: a gated keychain read can wait on the system unlock
    /// sheet for as long as the person takes.
    @State private var busy = WelcomeBusy()
    @State private var moreOpen = false
    /// A create waiting for the replace confirmation (nil: no alert).
    @State private var pendingCreate: OnboardingAction?
    /// A create tapped before the boot check of the saved wallet answered
    /// (`createGuardPending`): held, then confirmed only if a saved wallet is
    /// really there, else run as tapped.
    @State private var heldCreate: OnboardingAction?

    /// Every create path goes through here. A held create is busy from the tap
    /// (it is competing work waiting to start), recording the counter then;
    /// its later release dispatches without recording again.
    private func guardCreate(_ create: OnboardingAction) {
        let o = model.onboarding
        switch busy.routeCreate(guardPending: o.createGuardPending, replacesSaved: o.createReplacesSaved,
                                answers: o.welcomeAnswers, shellStarts: model.shellStarts) {
        case .hold: heldCreate = create
        case .confirm: pendingCreate = create
        case .send: send(create)
        }
    }

    /// Marks the screen busy for a create or Continue that is being sent. A
    /// held create is already busy, so its counter is not recorded again.
    private func send(_ action: OnboardingAction, continuing isContinue: Bool = false) {
        if !busy.isBusy { busy.begin(continuing: isContinue, answers: model.onboarding.welcomeAnswers, shellStarts: model.shellStarts) }
        model.dispatch(.onboarding(action))
    }

    private func releaseHeldCreate() {
        guard let held = heldCreate, !model.onboarding.createGuardPending else { return }
        heldCreate = nil
        if model.onboarding.createReplacesSaved { pendingCreate = held } else { send(held) }
    }

    /// The shell stopped or was replaced: no answer will come for what was sent.
    private func observeShell() {
        busy.observe(stopped: model.failure != nil || model.canRetry, shellStarts: model.shellStarts)
    }

    private var isBusy: Bool { busy.isBusy || AppModel.previewBusy }
    private var isContinuing: Bool { busy.isContinuing || (AppModel.previewBusy && saved) }

    private var pinnedActions: Bool { !typeSize.isAccessibilitySize && verticalSizeClass != .compact }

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
                Spacer(minLength: typeSize.isAccessibilitySize ? 0 : 24)
                // At the accessibility sizes the tile is dropped so the main
                // button is on the first screen.
                if !typeSize.isAccessibilitySize {
                    Image(systemName: "square.and.pencil")
                        .font(.system(size: 48, weight: .regular))
                        .foregroundStyle(.white)
                        .frame(width: 96, height: 96)
                        .background(Color.accentColor, in: RoundedRectangle(cornerRadius: 24, style: .continuous))
                        .accessibilityHidden(true)
                }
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
                // At the accessibility sizes and on short (landscape) heights the
                // buttons would cover most of the screen, so they scroll instead.
                if !pinnedActions { actions.padding(.top, 12) }
            }
            .padding()
            .readableColumn(520)
        }
        .modifier(PinnedActions(pinned: pinnedActions) { actions })
        #if os(iOS)
        .navigationBarHidden(true)
        #endif
        .screenRoot(.onboarding, readout: model.testReadout)
        .onChange(of: model.onboarding.createGuardPending) { releaseHeldCreate() }
        .onChange(of: model.onboarding.welcomeAnswers) { busy.observe(answers: model.onboarding.welcomeAnswers, leaving: model.route != .onboarding) }
        .onChange(of: model.failure) { observeShell() }
        .onChange(of: model.canRetry) { observeShell() }
        .onChange(of: model.shellStarts) { observeShell() }
        .alert(
            model.onboarding.createReplaceTitle.isEmpty ? "Replace the saved key?" : model.onboarding.createReplaceTitle,
            isPresented: Binding(get: { pendingCreate != nil }, set: { if !$0 { pendingCreate = nil } })
        ) {
            Button("Replace key", role: .destructive) {
                let create = pendingCreate
                pendingCreate = nil
                model.dispatch(.onboarding(.createAcknowledgeReplace))
                if let create { send(create) }
            }
            Button("Cancel", role: .cancel) {
                pendingCreate = nil
                busy.cancel()
            }
        } message: {
            Text(model.onboarding.createReplaceWarning)
        }
    }

    @ViewBuilder
    private var actions: some View {
        VStack(spacing: 10) {
            if saved {
                savedKeyNotice
                Button { send(.restoreSavedKey, continuing: true) } label: {
                    if isContinuing {
                        let busyLayout = typeSize.isAccessibilitySize ? AnyLayout(VStackLayout(spacing: 8))
                                                                       : AnyLayout(HStackLayout(spacing: 8))
                        busyLayout { ProgressView(); Text("Opening…") }.frame(maxWidth: .infinity)
                    } else {
                        Text("Continue with saved key").frame(maxWidth: .infinity)
                    }
                }
                .primaryButton()
                .disabled(isBusy)
                .driverID("onboarding.restore-saved-key")
                Button { guardCreate(.doorCreateDevice(24)) } label: {
                    Text("Create a new key").frame(maxWidth: .infinity)
                }
                .secondaryButton()
                .controlSize(.large)
                .disabled(isBusy)
                .driverID("onboarding.door-create-device")
            } else {
                Button { guardCreate(.doorCreateDevice(24)) } label: {
                    Text("Create a new key").frame(maxWidth: .infinity)
                }
                .primaryButton()
                .disabled(isBusy)
                .driverID("onboarding.door-create-device")
            }
            Button { model.dispatch(.onboarding(.doorImport)) } label: {
                Text("I already have a key").frame(maxWidth: .infinity)
            }
            .secondaryButton()
            .controlSize(.large)
            .disabled(isBusy)
            .driverID("onboarding.door-import")
            DisclosureGroup(isExpanded: $moreOpen) {
                VStack(spacing: 0) {
                    moreRow("Create with 12 words", .doorCreateDevice(12))
                        .driverID("onboarding.create-12")
                    moreRow("Create with 18 words", .doorCreateDevice(18))
                        .driverID("onboarding.create-18")
                    moreRow("Create with dice rolls…", .doorCreateDice(24))
                        .driverID("onboarding.create-dice")
                }
                .tint(.primary)
            } label: {
                Text("More options")
            }
            .disclosureGroupStyle(MoreOptionsStyle())
            .tint(.primary)
            .frame(minHeight: 44)
        }
    }

    private var moreRowHeight: CGFloat {
        #if os(macOS)
        28
        #else
        44
        #endif
    }

    private func moreRow(_ title: String, _ create: OnboardingAction) -> some View {
        Button { guardCreate(create) } label: {
            Text(title)
                .multilineTextAlignment(.leading)
                .padding(.vertical, typeSize.isAccessibilitySize ? 8 : 0)
                .frame(maxWidth: .infinity, minHeight: moreRowHeight, alignment: .leading)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(isBusy)
    }

    /// The saved-key line: key glyph and one sentence. The action itself is
    /// the main button below it.
    private var savedKeyNotice: some View {
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Image(systemName: "key").foregroundStyle(.secondary)
            Text("A saved key was found on this \(deviceName).").foregroundStyle(.primary)
        }
        .font(.subheadline)
        .frame(maxWidth: .infinity, alignment: .leading)
        .accessibilityElement(children: .combine)
        .driverID("onboarding.saved-key-notice")
    }
}

/// A disclosure whose whole label row is one Button that toggles it: it works
/// from the keyboard and on the Mac, where the stock control toggles only from
/// its chevron.
private struct MoreOptionsStyle: DisclosureGroupStyle {
    private func chevron(_ expanded: Bool) -> some View {
        Image(systemName: "chevron.right")
            .font(.footnote.weight(.semibold))
            .rotationEffect(.degrees(expanded ? 90 : 0))
            .frame(width: 12)
            .accessibilityHidden(true)
    }

    func makeBody(configuration: Configuration) -> some View {
        VStack(spacing: 0) {
            Button {
                configuration.isExpanded.toggle()
            } label: {
                HStack {
                    #if os(macOS)
                    // A Mac disclosure triangle leads the label.
                    chevron(configuration.isExpanded)
                    configuration.label
                    Spacer(minLength: 8)
                    #else
                    configuration.label
                    Spacer(minLength: 8)
                    chevron(configuration.isExpanded)
                    #endif
                }
                .frame(minHeight: 44)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .driverID("onboarding.more-options")
            .accessibilityAddTraits(.isButton)
            .accessibilityValue(configuration.isExpanded
                ? String(localized: "Expanded") : String(localized: "Collapsed"))
            if configuration.isExpanded { configuration.content }
        }
    }
}

/// Welcome's busy state. Begins when a create or Continue is sent (or a create
/// is held for the boot check), recording the shell's `welcomeAnswers` counter
/// and the shell generation at that moment. It ends when the published counter
/// differs from the recorded one (the shell raises it by exactly one whenever a
/// Welcome create or restore finishes, however it ends, so the same error text
/// twice still counts), or when the shell stops (`failure`/`canRetry`) or a new
/// shell is attached (`shellStarts` moved: its counter restarts at 0 and could
/// equal the recorded one). Nothing else ends it: not a route or status change,
/// not a toast tick, and there is no timer.
struct WelcomeBusy: Equatable {
    private(set) var isBusy = false
    private(set) var isContinuing = false
    private var recorded: UInt64 = 0
    private var recordedShell = 0

    mutating func begin(continuing: Bool, answers: UInt64, shellStarts: Int = 0) {
        isBusy = true
        isContinuing = continuing
        recorded = answers
        recordedShell = shellStarts
    }

    /// `leaving`: the same snapshot already moved the route off Welcome (a
    /// success). The outgoing view may stay on screen through the transition,
    /// so it stays busy and a second tap cannot send a second create.
    mutating func observe(answers: UInt64, leaving: Bool = false) {
        guard isBusy, answers != recorded, !leaving else { return }
        cancel()
    }

    mutating func observe(stopped: Bool, shellStarts: Int) {
        guard isBusy, stopped || shellStarts != recordedShell else { return }
        cancel()
    }

    enum CreateRoute: Equatable { case hold, confirm, send }

    /// Where a tapped create goes. A create held for the boot check is busy
    /// from this tap (every create row, Continue and the import door stay
    /// disabled), recording the counter now; its later release is sent
    /// without recording again.
    mutating func routeCreate(guardPending: Bool, replacesSaved: Bool, answers: UInt64, shellStarts: Int) -> CreateRoute {
        if guardPending {
            begin(continuing: false, answers: answers, shellStarts: shellStarts)
            return .hold
        }
        return replacesSaved ? .confirm : .send
    }

    mutating func cancel() {
        isBusy = false
        isContinuing = false
    }
}
