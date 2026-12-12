import SwiftUI

/// Dice entry. The roll counter and the live SHA-256 of the rolls are the point
/// of the screen: at any moment the hash on screen can be checked against
/// `echo -n <rolls> | shasum -a 256`. Controls: one native button per die face
/// (an SF Symbol die), Undo, Start over (which asks first once there are more
/// than 5 rolls, in a native confirmation dialog) and the prominent
/// "Create seed from these rolls".
struct DiceScreen: View {
    let model: AppModel
    var showsBack = true
    @State private var decided = false

    private var count: Int { Int(model.ui.diceCount) }
    private var needed: Int { Int(model.dice.diceNeeded) }
    private var ready: Bool { model.dice.diceReady }
    private var words: Int32 { model.ui.newWordCount }

    var body: some View {
        Form {
            Section {
                VStack(spacing: 4) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) {
                        Text("\(count)")
                            .font(.system(size: 44, weight: .bold, design: .rounded).monospacedDigit())
                            .foregroundStyle(ready ? Color.bitcoinOrange : Color.primary)
                        Text(count == 1 ? "roll" : "rolls").font(.headline).foregroundStyle(.secondary)
                    }
                    .accessibilityElement(children: .combine)
                    .driverID("dice.count", value: "\(count)")
                    Text(ready
                         ? "Enough for \(words) words. Keep going if you like, more rolls never hurt."
                         : "\(max(needed - count, 0)) more needed for \(words) words")
                        .font(.subheadline)
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                    if !model.dice.diceWarning.isEmpty {
                        Label(model.dice.diceWarning, systemImage: "exclamationmark.triangle")
                            .font(.footnote)
                            .foregroundStyle(.red)
                            .multilineTextAlignment(.center)
                    }
                }
                .frame(maxWidth: .infinity)
            }
            Section {
                Text(model.ui.diceHash.reveal() + model.dice.diceHash2.reveal())
                    .font(.system(.footnote, design: .monospaced))
                    .textSelection(.enabled)
                    .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                    .accessibilityLabel("SHA-256 of your rolls so far")
            } header: {
                Text("SHA-256 of your rolls so far")
            }
            Section {
                LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 10), count: 3), spacing: 10) {
                    ForEach(1...6, id: \.self) { n in
                        Button { model.dispatch(.ui(.diceRoll(Int32(n)))) } label: {
                            Image(systemName: "die.face.\(n)")
                                .font(.system(size: 34))
                                .frame(maxWidth: .infinity, minHeight: 54)
                        }
                        .secondaryButton()
                        .accessibilityLabel("Roll \(n)")
                        .driverRowID("dice.face.<n>", n)
                    }
                }
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
                HStack(spacing: 10) {
                    Button { model.dispatch(.dice(.diceUndo)) } label: {
                        Label("Undo", systemImage: "arrow.uturn.backward").frame(maxWidth: .infinity, minHeight: 32)
                    }
                    .secondaryButton()
                    .driverID("dice.dice-undo")
                    startOver
                }
                .listRowBackground(Color.clear)
                .listRowInsets(EdgeInsets())
            }
            Section {
                Text("Check it yourself: put the same digits through any SHA-256 tool. The result is the number above, and that number is your seed.")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
            }
        }
        .formStyle(.grouped)
        .readableColumn(640)
        .navigationTitle("Roll the dice")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .bottomAction {
            Button { model.dispatch(.dice(.diceContinue)) } label: {
                Text("Create seed from these rolls").frame(maxWidth: .infinity)
            }
            .primaryButton()
            .disabled(!ready)
            .driverID("dice.dice-continue")
        }
        .screenChrome(model: model, showsBack: showsBack)
        .screenRoot(.dice, readout: model.testReadout)
    }

    /// More than 5 rolls: ask first (the shell's `OpenDiceClearConfirm`);
    /// otherwise clear straight away.
    @ViewBuilder
    private var startOver: some View {
        if count > 5 { startOverButton.modifier(clearDialog) } else { startOverButton }
    }

    @ViewBuilder
    private var startOverButton: some View {
        let label = Label("Start over", systemImage: "arrow.counterclockwise").frame(maxWidth: .infinity, minHeight: 32)
        if count > 5 {
            Button(role: .destructive) { model.dispatch(.ui(.openDiceClearConfirm)) } label: { label }
                .secondaryButton()
                .driverID("ui.open-dice-clear-confirm")
        } else {
            Button(role: .destructive) { model.dispatch(.ui(.diceClear)) } label: { label }
                .secondaryButton()
                .driverID("ui.dice-clear")
        }
    }

    /// Attached to the button, so on a phone the system shows it where the
    /// finger is and includes the Keep rolling row. Only with more than 5
    /// rolls: below that there is nothing to confirm.
    private var clearDialog: ClearDialog { ClearDialog(model: model, count: count, decided: $decided) }
}

private struct ClearDialog: ViewModifier {
    let model: AppModel
    let count: Int
    @Binding var decided: Bool
    private var presented: Binding<Bool> {
        Binding(
            get: { model.ui.showDiceClearConfirm },
            set: { shown in
                // Dismissed some other way than a button (tap outside, Escape):
                // that is "Keep rolling", which is the shell's back.
                if !shown && model.ui.showDiceClearConfirm && !decided { model.dispatch(.ui(.navBack)) }
                if !shown { decided = false }
            })
    }

    @ViewBuilder private var actions: some View {
        Button("Discard", role: .destructive) {
            decided = true
            model.dispatch(.ui(.diceClear))
        }
        .driverID("ui.dice-clear", variant: "discard")
        Button("Keep rolling", role: .cancel) {
            decided = true
            model.dispatch(.ui(.navBack))
        }
    }

    func body(content: Content) -> some View {
        #if os(macOS)
        // A sheet, not an alert: a Mac alert activates the app, a sheet on
        // the window does not (the test driver relies on that).
        content.sheet(isPresented: presented) {
            VStack(spacing: 14) {
                Text("Discard \(count) rolls?").font(.headline)
                Text(message).foregroundStyle(.secondary).multilineTextAlignment(.center)
                HStack {
                    Button("Keep rolling", role: .cancel) {
                        decided = true
                        model.dispatch(.ui(.navBack))
                    }
                    .keyboardShortcut(.cancelAction)
                    Button("Discard", role: .destructive) {
                        decided = true
                        model.dispatch(.ui(.diceClear))
                    }
                    .driverID("ui.dice-clear", variant: "discard")
                }
                .controlSize(.large)
            }
            .padding(24)
            .frame(width: 340)
        }
        #else
        content.confirmationDialog("Discard \(count) rolls?", isPresented: presented, titleVisibility: .visible) { actions } message: { Text(message) }
        #endif
    }

    private var message: String { "You'll start again from zero and have to re-roll them." }
}
