#if os(macOS)
import SwiftUI

/// macOS structure: sidebar (notebooks, wallet) and a detail column that
/// renders the shell's current route; terms is a sheet. Settings is the
/// standard Settings scene. Wave 2 adds the notes-list column. Selection and
/// the back button are derived from / sent to the shell; no own state.
struct RootView: View {
    let model: AppModel

    private var termsSheet: Bool { model.route == .terms }

    var body: some View {
        NavigationSplitView {
            Sidebar(model: model)
                .navigationSplitViewColumnWidth(min: 180, ideal: 220, max: 320)
        } detail: {
            if termsSheet {
                Color.clear
            } else {
                RoutedScreen(model: model, route: model.route, showsBack: !model.route.isSectionRoot)
            }
        }
        .frame(minWidth: 760, minHeight: 480)
        .tint(.bitcoinOrange)
        .sheet(isPresented: Binding(
            get: { termsSheet },
            set: { if !$0 && termsSheet { model.dispatch(.ui(.navBack)) } }
        )) {
            TermsScreen(model: model, showsBack: true)
                .frame(minWidth: 460, idealWidth: 540, minHeight: 380, idealHeight: 460)
                .interactiveDismissDisabled(model.ui.termsAcceptMode)
                .tint(.bitcoinOrange)
        }
    }
}

private enum SidebarItem: Hashable, CaseIterable {
    case notebooks, coins, activity, funding

    init?(route: Route) {
        switch route {
        case .notebooks, .home, .note, .compose, .contacts, .payFrom, .change, .confirm: self = .notebooks
        case .coins, .sweep: self = .coins
        case .activity: self = .activity
        case .fundingWallets, .fundingWallet, .exportPsbt, .importSignedPsbt: self = .funding
        default: return nil
        }
    }

    var title: String {
        switch self {
        case .notebooks: "Notebooks"
        case .coins: "Coins"
        case .activity: "Transactions"
        case .funding: "External wallets"
        }
    }
    var symbol: String {
        switch self {
        case .notebooks: "note.text"
        case .coins: "bitcoinsign.circle"
        case .activity: "list.bullet.rectangle"
        case .funding: "externaldrive"
        }
    }
    var action: Action {
        switch self {
        case .notebooks: .ui(.openNotebooks)
        case .coins: .settings(.openCoins)
        case .activity: .ui(.openActivity)
        case .funding: .ui(.openFunding)
        }
    }
}

private struct Sidebar: View {
    let model: AppModel

    var body: some View {
        List(selection: Binding<SidebarItem?>(
            get: { SidebarItem(route: model.route) },
            set: { if let item = $0, item != SidebarItem(route: model.route) { model.dispatch(item.action) } }
        )) {
            Section("Notes") { row(.notebooks) }
            Section("Wallet") { row(.coins); row(.activity); row(.funding) }
        }
        .safeAreaInset(edge: .bottom) {
            SettingsLink { Label("Settings…", systemImage: "gearshape").frame(maxWidth: .infinity, alignment: .leading) }
                .buttonStyle(.plain)
                .padding(10)
        }
    }

    private func row(_ item: SidebarItem) -> some View {
        Label(item.title, systemImage: item.symbol).tag(item)
    }
}

/// The Settings scene (Cmd+,): General is a placeholder until Wave 3, About
/// shows the same `InfoView` as the About screen.
struct MacSettingsView: View {
    let model: AppModel

    var body: some View {
        TabView {
            Tab("General", systemImage: "gearshape") {
                ContentUnavailableView("Settings", systemImage: "hammer",
                                       description: Text("Not built natively yet."))
            }
            Tab("About", systemImage: "info.circle") {
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        Text(model.info.infoTitle).font(.title.bold())
                        InfoContent(info: model.info)
                    }
                    .padding()
                }
            }
        }
        .frame(width: 520, height: 380)
        .tint(.bitcoinOrange)
    }
}
#endif
