import SwiftUI

/// "Write down your recovery phrase": an amber warning, the words numbered down
/// the columns (`WordGrid`), a footnote, and the primary "I wrote them down".
/// There is NO Copy action (the words are written on paper) and NO Regenerate
/// anywhere: regenerating in one tap can leave a mixed paper copy, so new words
/// come from going Back and choosing "Create a new key" again. The window is
/// capture-proof while this is up (`AppModel.secureScreen`).
struct BackupWordsScreen: View {
    let model: AppModel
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
        StepScaffold(model: model, title: "Write down your recovery phrase",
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
        .screenRoot(.backupWords, readout: model.testReadout)
    }
}
