import SwiftUI

/// The screen for a route: native where built (Wave 0: info, terms), the
/// generic placeholder for the rest.
struct RoutedScreen: View {
    let model: AppModel
    let route: Route
    var showsBack: Bool

    var body: some View {
        switch route {
        case .info: InfoScreen(model: model, showsBack: showsBack)
        case .terms: TermsScreen(model: model, showsBack: showsBack)
        default: PlaceholderScreen(model: model, route: route, showsBack: showsBack)
        }
    }
}
