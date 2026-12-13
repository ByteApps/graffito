import SwiftUI

/// Roll the dice. The roll counter and the live SHA-256 fingerprint of the rolls
/// are the point of the screen: the two hash lines can be checked against
/// `echo -n <rolls> | shasum -a 256`. Controls: one native button per die face,
/// Undo and Start over as plain text buttons, and the primary "Create key from
/// these rolls" (disabled until there are enough). Start over asks first once
/// there are more than 5 rolls, in a native alert.
struct DiceScreen: View {
    let model: AppModel
    @State private var decided = false
    /// The alert is raised a moment after the flag turns true: one that is true on
    /// the very first frame (a fixture, a restored state) is not shown by iOS.
    @State private var raised = false
    @Environment(\.dynamicTypeSize) private var typeSize

    private var count: Int { Int(model.ui.diceCount) }
    private var needed: Int { Int(model.dice.diceNeeded) }
    private var ready: Bool { model.dice.diceReady }
    private var words: Int32 { model.ui.newWordCount }
    private var unit: String { count == 1 ? "roll" : "rolls" }

    private var note: String {
        ready ? "Enough for \(words) words. Keep going if you like, more rolls never hurt."
              : "\(max(needed - count, 0)) more needed for \(words) words"
    }

    var body: some View {
        StepScaffold(model: model, title: "Roll the dice",
                     primary: StepButton(title: "Create key from these rolls", id: "dice.dice-continue", enabled: ready) {
                         model.dispatch(.dice(.diceContinue))
                     }) {
            Form {
                // At the accessibility sizes the instruction, the count and the
                // fingerprint wrap over many lines, so the dice come first and
                // stay above the fold.
                if typeSize.isAccessibilitySize {
                    diceSection; headerSection; fingerprint
                } else {
                    headerSection; fingerprint; diceSection
                }
                Section {
                    Text("Check it yourself: put the same digits through any SHA-256 tool. The result is the number above, and that number is your key.")
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
                }
            }
            .formStyle(.grouped)
        }
        .alert("Start over?", isPresented: confirmBinding) {
            Button("Cancel", role: .cancel) {
                decided = true
                model.dispatch(.ui(.navBack))
            }
            Button("Start Over", role: .destructive) {
                decided = true
                model.dispatch(.ui(.diceClear))
            }
        } message: {
            Text("This clears all \(count) \(unit). You can't undo this.")
        }
        .task(id: model.ui.showDiceClearConfirm) {
            if model.ui.showDiceClearConfirm {
                try? await Task.sleep(for: .milliseconds(250))
                raised = model.ui.showDiceClearConfirm
            } else { raised = false }
        }
        .screenRoot(.dice, readout: model.testReadout)
    }

    /// The shell's own flag drives the alert; a dismissal that is no button (a
    /// tap outside, Escape) is Cancel, which is the shell's back.
    private var confirmBinding: Binding<Bool> {
        Binding(
            get: { model.ui.showDiceClearConfirm && raised },
            set: { shown in
                if !shown && model.ui.showDiceClearConfirm && raised && !decided { model.dispatch(.ui(.navBack)) }
                if !shown { decided = false }
            })
    }

    private var headerSection: some View {
        Section {
            VStack(alignment: .leading, spacing: 6) {
                Text("Roll a real die, then tap the number you rolled.")
                    .driverText("Roll a real die, then tap the number you rolled.")
                HStack(alignment: .firstTextBaseline, spacing: 8) {
                    Text("\(count)")
                        .font(.system(.largeTitle, design: .rounded).bold().monospacedDigit())
                        .foregroundStyle(ready ? Color.accentColor : Color.primary)
                    Text(unit).font(.headline).foregroundStyle(.secondary)
                }
                .accessibilityElement(children: .combine)
                .driverID("dice.count", value: "\(count)")
                Text(note)
                    .font(.subheadline)
                    .foregroundStyle(.secondary)
                    .driverText(note)
                if !model.dice.diceWarning.isEmpty {
                    Label(model.dice.diceWarning, systemImage: "exclamationmark.triangle")
                        .font(.footnote)
                        .foregroundStyle(.red)
                }
            }
            .listRowBackground(Color.clear)
            .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
        }
    }

    private var fingerprint: some View {
        Section {
            VStack(alignment: .leading, spacing: 4) {
                Text("Fingerprint of your rolls (SHA-256)")
                    .driverText("Fingerprint of your rolls (SHA-256)")
                    .font(.footnote)
                    .foregroundStyle(.secondary)
                let h1 = model.ui.diceHash.reveal(), h2 = model.dice.diceHash2.reveal()
                if h1.isEmpty && h2.isEmpty {
                    Text("Appears with your first roll.")
                        .font(.system(.footnote, design: .monospaced))
                        .foregroundStyle(.secondary)
                } else {
                    VStack(alignment: .leading, spacing: 2) {
                        hashLine(h1)
                        hashLine(h2)
                    }
                    .textSelection(.enabled)
                    .accessibilityElement(children: .combine)
                    .driverID("dice.fingerprint", value: h1 + h2)
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .accessibilityElement(children: .combine)
        }
    }

    private func hashLine(_ text: String) -> some View {
        Text(text)
            .font(.system(.footnote, design: .monospaced))
            .lineLimit(typeSize.isAccessibilitySize ? nil : 1)
            .minimumScaleFactor(0.5)
    }

    private var diceSection: some View {
        Section {
            VStack(spacing: 4) {
                HStack(alignment: .firstTextBaseline) {
                    Text("Last rolls").font(.footnote).foregroundStyle(.secondary)
                        .driverText("Last rolls")
                    Spacer()
                    Text(model.recentRolls.isEmpty ? "\u{2013}" : model.recentRolls.map(String.init).joined(separator: " "))
                        .font(.system(.body, design: .monospaced))
                        .lineLimit(1)
                        .minimumScaleFactor(0.6)
                        .driverID("dice.recent", value: model.recentRolls.map(String.init).joined())
                }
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
                HStack {
                    Button { model.dispatch(.dice(.diceUndo)) } label: {
                        Text("Undo").frame(minHeight: 44).contentShape(Rectangle())
                    }
                        .buttonStyle(.borderless)
                        .disabled(count == 0)
                        .driverID("dice.dice-undo")
                    Spacer()
                    startOver
                }
            }
            .listRowBackground(Color.clear)
            .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 0, trailing: 4))
        }
    }

    /// More than 5 rolls: ask first (the shell's `OpenDiceClearConfirm`);
    /// otherwise clear straight away.
    @ViewBuilder
    private var startOver: some View {
        if count > 5 {
            Button { model.dispatch(.ui(.openDiceClearConfirm)) } label: {
                Text("Start over").frame(minHeight: 44).contentShape(Rectangle())
            }
                .buttonStyle(.borderless)
                .driverID("ui.open-dice-clear-confirm")
        } else {
            Button { model.dispatch(.ui(.diceClear)) } label: {
                Text("Start over").frame(minHeight: 44).contentShape(Rectangle())
            }
                .buttonStyle(.borderless)
                .disabled(count == 0)
                .driverID("ui.dice-clear")
        }
    }
}
