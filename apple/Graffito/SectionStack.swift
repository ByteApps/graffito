import SwiftUI

/// One section's NavigationStack, on both platforms: the stack is the shell's
/// route (a section root alone, or the root with the route pushed on it) and
/// keeps no state of its own. A user pop (back button, swipe) is sent to the
/// shell as `navBack`; if the shell stays put, the model bumps `navResync` and
/// the stack is rebuilt from the route. Only the section the route belongs to
/// draws.
struct SectionStack: View {
    let model: AppModel
    let section: AppSection

    var body: some View {
        if model.route.section == section {
            let route = model.route
            let atRoot = route.isSectionRoot
            let _ = model.navResync   // a pop the shell ignored: re-read the route
            NavigationStack(path: Binding(
                get: { atRoot ? [] : [route] },
                set: { newPath in
                    if newPath.isEmpty && !atRoot { Task { await model.userPopped(from: route) } }
                }
            )) {
                RoutedScreen(model: model, route: atRoot ? route : section.defaultRoot, showsBack: false)
                    .navigationDestination(for: Route.self) { pushed in
                        RoutedScreen(model: model, route: pushed, showsBack: true)
                    }
            }
            .id(model.navResync)
        } else {
            Color.clear
        }
    }
}
