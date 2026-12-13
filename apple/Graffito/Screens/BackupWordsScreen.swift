import SwiftUI

/// "Your recovery phrase": an amber warning, the words numbered down the
/// columns (`WordGrid`), a footnote, and the primary "I wrote them down". There
/// is NO Copy action: the words are written on paper. Regenerate and the own
/// randomness prompt live in a toolbar Menu (a dice phrase has neither: new
/// words would no longer match the rolls the person watched). The window is
/// capture-proof while this is up (`AppModel.secureScreen`).
struct BackupWordsScreen: View {
    let model: AppModel
    @State private var ownRandomnessOpen = false
    @State private var randomness = ""

    private var fromDice: Bool { model.backupWords.seedFromDice }
    private var words: [String] { model.ui.backupWordList.reveal() }

    private var deviceNoun: String {
        #if os(macOS)
        "a computer"
        #else
        UIDevice.current.userInterfaceIdiom == .pad ? "a tablet" : "a phone"
        #endif
    }

    private var footnote: String {
        (fromDice ? "Made from your dice rolls only. " : "")
            + "This key lives on \(deviceNoun) that's online, so keep only small amounts here. You can see these words again in Settings."
    }

    var body: some View {
        StepScaffold(model: model, title: "Your recovery phrase",
                     primary: StepButton(title: "I wrote them down", id: "backup-words.backup-continue") {
                         model.dispatch(.backupWords(.backupContinue))
                     }) {
            ScrollView {
                VStack(alignment: .leading, spacing: 16) {
                    AmberCallout(text: "Anyone with these words can spend your funds and read every private note. Write them on paper, never a screenshot.")
                        // Capped so the words stay on screen at the largest text size.
                        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                    WordGrid(words: words)
                        .padding(12)
                        .frame(maxWidth: .infinity)
                        .background(GroupedColors.card, in: RoundedRectangle(cornerRadius: 20, style: .continuous))
                        .driverID("backup-words.words", value: "\(words.count) words")
                    Text(footnote)
                        .font(.footnote)
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 4)
                        .driverText(footnote)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 8)
            }
            .background(GroupedColors.background)
        }
        .toolbar {
            if !fromDice {
                ToolbarItem(placement: .primaryAction) {
                    Menu {
                        Button("Regenerate", systemImage: "arrow.clockwise") { regenerate() }
                            .accessibilityIdentifier("backup-words.regenerate-words")
                        Button("Add your own randomness…", systemImage: "dice") { ownRandomnessOpen = true }
                            .accessibilityIdentifier("backup-words.advanced-toggle")
                    } label: {
                        Label("More", systemImage: "ellipsis.circle")
                    }
                    .accessibilityIdentifier("backup-words.menu")
                }
            }
        }
        .alert("Add your own randomness", isPresented: $ownRandomnessOpen) {
            TextField("Type anything", text: $randomness)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
            Button("Cancel", role: .cancel) { randomness = "" }
            Button("Make new words") { addRandomness() }
                .disabled(randomness.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        } message: {
            Text("Type anything. It is mixed with this device's own randomness and makes a new phrase.")
        }
        .driverAction("backup-words.regenerate-words") { regenerate() }
        .driverAction("backup-words.advanced-toggle") { ownRandomnessOpen = true }
        .screenRoot(.backupWords, readout: model.testReadout)
    }

    private func regenerate() { model.dispatch(.backupWords(.regenerateWords)) }

    private func addRandomness() {
        model.edit(.entropySalt, randomness)
        regenerate()
        randomness = ""
    }
}
