import SwiftUI

/// "Check your backup": the words asked for (`quizPositions`), one labelled
/// field each. The answer is the fields' texts joined with "\n" (Contract 5:
/// field k is position k, empty fields kept); it is sent as `ViewInput.QuizAnswer`
/// on every edit and as the `QuizSubmit` payload. After a failed verify the
/// shell names the wrong positions and each field shows its own message.
/// The window is capture-proof while this is up (the fields hold the phrase).
struct QuizScreen: View {
    let model: AppModel
    @FocusState private var focus: Int?
    /// Fields edited since the last verify: their old error no longer applies.
    @State private var edited: Set<Int> = []

    private var positions: [Int] { model.quiz.quizPositions.map(Int.init) }
    private var count: Int { max(positions.count, 1) }

    /// The shell's answer text split back into fields (field k is position k).
    private var fields: [String] {
        let text = model.text(.quizAnswer)
        var parts = text.isEmpty ? [] : text.components(separatedBy: "\n")
        while parts.count < count { parts.append("") }
        return Array(parts.prefix(count))
    }

    private var filled: Bool { fields.allSatisfy { !$0.trimmingCharacters(in: .whitespaces).isEmpty } }

    private var prompt: String {
        guard positions.count >= 2 else {
            return model.quiz.quizPrompt.isEmpty ? "Enter the words you were asked for." : model.quiz.quizPrompt
        }
        let head = positions.dropLast().map(String.init).joined(separator: ", ")
        return "Enter words \(head) and \(positions.last!) of your recovery phrase."
    }

    private func setField(_ i: Int, _ value: String) {
        var f = fields
        guard i < f.count else { return }
        f[i] = value.replacingOccurrences(of: "\n", with: " ").trimmingCharacters(in: .whitespaces)
        edited.insert(i)
        model.edit(.quizAnswer, f.joined(separator: "\n"))
    }

    private func submit() {
        guard filled else { return }
        edited = []
        model.dispatch(.quiz(.quizSubmit(Secret(revealing: model.text(.quizAnswer)))))
    }

    private func wrong(_ i: Int) -> Bool {
        i < positions.count && model.quiz.quizWrongPositions.contains(Int32(positions[i])) && !edited.contains(i)
    }

    var body: some View {
        StepScaffold(model: model, title: "Check your backup",
                     primary: StepButton(title: "Verify", id: "quiz.quiz-submit", enabled: filled) { submit() }) {
            Form {
                Section {
                    Text(prompt)
                        .font(.body)
                        .listRowBackground(Color.clear)
                        .listRowInsets(EdgeInsets(top: 0, leading: 4, bottom: 4, trailing: 4))
                        .driverID("quiz.prompt", value: prompt)
                        .driverText(prompt)
                }
                Section {
                    ForEach(0..<count, id: \.self) { i in row(i) }
                } footer: {
                    Text("Look at what you wrote on paper, not at this device.")
                }
                if model.quiz.quizWrongPositions.isEmpty {
                    Section { StatusLine(model: model) }.listRowBackground(Color.clear)
                }
            }
            .formStyle(.grouped)
            .scrollDismissesKeyboard(.interactively)
        }
        .onChange(of: model.quiz.quizWrongPositions) { _, _ in edited = [] }
        .screenRoot(.quiz, readout: model.testReadout)
    }

    private func row(_ i: Int) -> some View {
        let label = i < positions.count ? "Word \(positions[i])" : "Words"
        let bad = wrong(i)
        return VStack(alignment: .leading, spacing: 4) {
            LabeledContent {
                TextField(label, text: Binding(get: { let f = fields; return i < f.count ? f[i] : "" }, set: { setField(i, $0) }),
                          prompt: Text("Required"))
                    .labelsHidden()
                    .accessibilityLabel(label)
                    .multilineTextAlignment(.leading)
                    .autocorrectionDisabled()
                    #if os(iOS)
                    .textInputAutocapitalization(.never)
                    .keyboardType(.asciiCapable)
                    #endif
                    .focused($focus, equals: i)
                    .submitLabel(i == count - 1 ? .done : .next)
                    .onSubmit { if i == count - 1 { submit() } else { focus = i + 1 } }
                    .driverID(i < 3 ? "quiz.word-field-\(i + 1)" : "quiz.answer-field")
            } label: {
                Text(label).foregroundStyle(bad ? Color.red : Color.primary)
            }
            if bad {
                Text("\(label) doesn't match. Check your paper copy.")
                    .font(.footnote)
                    .foregroundStyle(.red)
                    .driverText("\(label) doesn't match. Check your paper copy.")
            }
        }
    }
}
