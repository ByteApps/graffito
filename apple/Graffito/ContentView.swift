import SwiftUI

struct ContentView: View {
    @Bindable var model: AppModel
    @State private var text = ""

    var body: some View {
        VStack(spacing: 16) {
            Text(model.version).font(.caption)
                .driverID("versionLabel", value: model.version)
            Text("\(model.demo.counter)").font(.largeTitle)
                .driverID("counterLabel", value: "\(model.demo.counter)")
            Button("Increment") { model.increment() }
                .driverID("incrementButton")
            TextField("Paste a key or phrase", text: $text)
                .textFieldStyle(.roundedBorder)
                .autocorrectionDisabled()
                #if os(iOS)
                .textInputAutocapitalization(.never)
                #endif
                .driverID("importField")
                .onChange(of: text) { _, new in model.setText(new) }
            Text(model.demo.detectedFormat)
                .driverID("formatLabel", value: model.demo.detectedFormat)
        }
        .padding()
    }
}
