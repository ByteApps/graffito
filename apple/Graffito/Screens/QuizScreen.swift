import SwiftUI

/// "Check your backup" (the Slint "Spot check"): three of the words, typed
/// back. The field sends `ViewInput.QuizAnswer`; Verify sends `QuizSubmit`.
struct QuizScreen: View {
    let model: AppModel
    var showsBack = true

    private var answer: Binding<String> {
        Binding(get: { model.text(.quizAnswer) }, set: { model.edit(.quizAnswer, $0) })
    }
    private func submit() { model.dispatch(.quiz(.quizSubmit(Secret(revealing: model.text(.quizAnswer))))) }

    var body: some View {
        Form {
            Section {
                Text(model.quiz.quizPrompt.isEmpty ? "Type the words you were asked for, separated by spaces." : model.quiz.quizPrompt)
                    .font(.body)
                    .driverID("quiz.prompt", value: model.quiz.quizPrompt)
                    .driverText(model.quiz.quizPrompt)
                TextField("Your answer", text: answer, prompt: Text("word  word  word").foregroundStyle(.secondary))
                    .labelsHidden()
                    .font(.system(.body, design: .monospaced))
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    .submitLabel(.done)
                    #endif
                    .frame(minHeight: 44)
                    .onSubmit(submit)
                    .driverID("quiz.answer-field")
            } footer: {
                Text("Look at what you wrote on paper, not at this device.")
            }
            Section { StatusLine(model: model) }
                .listRowBackground(Color.clear)
        }
        .formStyle(.grouped)
        .readableColumn(640)
        .navigationTitle("Check your backup")
        #if os(iOS)
        .navigationBarTitleDisplayMode(.inline)
        #endif
        .bottomAction {
            Button(action: submit) { Text("Verify").frame(maxWidth: .infinity) }
                .primaryButton()
                .driverID("quiz.quiz-submit")
        }
        .screenChrome(model: model, showsBack: showsBack)
        .screenRoot(.quiz, readout: model.testReadout)
    }
}
