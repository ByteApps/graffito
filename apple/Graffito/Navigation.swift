import Foundation

// The shell owns navigation: `GraffitoApp.route()` is the one current
// screen. Everything here only classifies a route for display (which tab or
// sidebar section it lives in, which route is a section's root) so the
// platform containers can derive their stack from it. There is no navigation
// state of the app's own.

extension Route {
    /// Kebab-case name used by fixtures, flows and the `screen.<name>` ids,
    /// e.g. `.importKey` -> "import-key".
    var slug: String {
        var out = ""
        for ch in "\(self)" {
            if ch.isUppercase { out.append("-"); out.append(contentsOf: ch.lowercased()) } else { out.append(ch) }
        }
        return out
    }

    /// Human title for the generic placeholder: "import-key" -> "Import key".
    var placeholderTitle: String {
        let words = slug.split(separator: "-").joined(separator: " ")
        return words.prefix(1).uppercased() + words.dropFirst()
    }

    /// The accessibility id of this screen's root element.
    var screenID: String { "screen.\(slug)" }

    var section: AppSection {
        switch self {
        case .onboarding, .entropySource, .dice, .backupWords, .quiz, .importKey:
            return .flow
        case .notebooks, .home, .note, .compose, .contacts, .payFrom, .change, .confirm,
             .nbkList, .nbkNotebook, .nbkAddBitcoin, .nbkWrite, .nbkReview, .nbkSent, .nbkFaster,
             .nbkOwnCard, .nbkRecordCard, .nbkCardSettings, .nbkContacts, .nbkAddContact, .nbkContact,
             .nbkCompare, .nbkNotePage, .nbkClose, .nbkStepReview, .nbkBitcoin, .nbkReceivedSats:
            return .notes
        case .coins, .activity, .sweep, .fundingWallets, .fundingWallet, .exportPsbt, .importSignedPsbt:
            return .wallet
        case .settings, .accountPicker, .publicKeys, .privateKeys, .quantumKeys, .info, .terms:
            return .settings
        }
    }

    /// True when the screen is a section's root (no back button, nothing
    /// pushed on the section's stack).
    var isSectionRoot: Bool { section.roots.contains(self) }

    /// Whether the screen shows a back control (iOS pushed screens and the
    /// macOS detail column both use this). The shell decides where back goes.
    var showsBack: Bool { !isSectionRoot }
}

/// Where a route is drawn: a full-screen flow without tabs, or one of the
/// three tabs of the iOS tab bar (the Mac sidebar and Settings scene follow
/// the same grouping).
enum AppSection: Hashable, CaseIterable {
    case flow, notes, wallet, settings

    var roots: [Route] {
        switch self {
        case .flow: [.onboarding]
        case .notes: [.notebooks, .nbkList]
        case .wallet: [.coins, .activity]
        case .settings: [.settings]
        }
    }

    var defaultRoot: Route { roots[0] }

    var title: String {
        switch self {
        case .flow: "Setup"
        case .notes: "Notes"
        case .wallet: "Wallet"
        case .settings: "Settings"
        }
    }

    var symbol: String {
        switch self {
        case .flow: "sparkles"
        case .notes: "note.text"
        case .wallet: "bitcoinsign.circle"
        case .settings: "gearshape"
        }
    }

    /// The action that takes the shell to this section's root.
    var openAction: Action? {
        switch self {
        case .flow: nil
        case .notes: .ui(.selectTab(.notes))
        case .wallet: .ui(.selectTab(.wallet))
        case .settings: .ui(.selectTab(.settings))
        }
    }
}
