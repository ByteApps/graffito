import SwiftUI

/// About & help. Everything comes from `InfoView`: the title and the body
/// text. The only action the screen sends is back (`ui.nav-back`).
struct InfoScreen: View {
    let model: AppModel
    var showsBack = true

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                #if os(macOS)
                Text(model.info.infoTitle).font(.largeTitle.bold()).driverText(model.info.infoTitle)
                #endif
                InfoContent(info: model.info)
            }
            .padding()
            .frame(maxWidth: 680, alignment: .leading)
            .frame(maxWidth: .infinity)
        }
        .navigationTitle(model.info.infoTitle)
        #if os(iOS)
        .navigationBarTitleDisplayMode(.large)
        #endif
        .screenChrome(model: model, showsBack: showsBack)
        .screenRoot(.info, readout: model.testReadout)
    }

    /// `info_show_slint` asks for the Slint attribution widget. The native app
    /// links no Slint, so it is read here and deliberately never drawn.
    var slintAttributionRequested: Bool { model.info.infoShowSlint }
}

/// The body text of the About screen, shared by the screen and the Mac
/// Settings scene's About tab.
struct InfoContent: View {
    let info: InfoView

    var body: some View {
        Text(linkified(info.infoBody))
            .font(.body)
            .textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading)
            .driverText(info.infoBody)
    }
}
