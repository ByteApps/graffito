import SwiftUI

/// Small pieces shared by the setup screens (onboarding to account picker).

/// The shell's status line (`UiView.status`): errors and mismatches from the
/// last action, shown under the controls. Empty text draws nothing.
struct StatusLine: View {
    let model: AppModel
    var body: some View {
        if !model.ui.status.isEmpty {
            Label(model.ui.status, systemImage: "exclamationmark.circle")
                .font(.footnote)
                .foregroundStyle(.red)
                .frame(maxWidth: .infinity, alignment: .leading)
                .accessibilityElement(children: .combine)
                .driverID("ui.status", value: model.ui.status)
                .driverText(model.ui.status)
        }
    }
}

/// A key, address or hash: monospaced, one line, truncated in the middle so
/// both ends stay readable, selectable and copyable through the system menu.
struct MonoLine: View {
    let text: String
    var style: Font.TextStyle = .footnote
    var body: some View {
        Text(text)
            .font(.system(style, design: .monospaced))
            .lineLimit(1)
            .truncationMode(.middle)
            .textSelection(.enabled)
    }
}

/// The primary action pinned under the content on a bar background: orange
/// prominent, at least 44 pt tall.
extension View {
    func bottomAction<Action: View>(@ViewBuilder _ action: () -> Action) -> some View {
        safeAreaInset(edge: .bottom) {
            action()
                // A pinned bar must not eat the screen at the accessibility
                // sizes: its labels stop growing at xxxLarge (still large).
                .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
                .frame(maxWidth: 520)
                .padding(.horizontal)
                .padding(.vertical, 10)
                .frame(maxWidth: .infinity)
                .background(.bar)
        }
    }

    /// A readable column for macOS windows and iPad widths; phones fill it.
    func readableColumn(_ width: CGFloat = 640) -> some View {
        frame(maxWidth: width).frame(maxWidth: .infinity)
    }
}

/// The recovery words as numbered cells, in the host's column count (2 on a
/// phone, 3 on a Mac window, one column at the accessibility sizes). The one
/// custom view of the backup screen: no native control shows a numbered grid.
/// Each cell is one accessibility element ("1, abandon") so VoiceOver reads
/// the phrase in order; nothing here logs or copies the words.
struct WordGrid: View {
    let words: [String]
    @Environment(\.dynamicTypeSize) private var typeSize

    private var columns: Int {
        if typeSize >= .accessibility1 { return 1 }
        #if os(macOS)
        return 3
        #else
        return 2
        #endif
    }

    var body: some View {
        LazyVGrid(columns: Array(repeating: GridItem(.flexible(), spacing: 8, alignment: .leading), count: columns), alignment: .leading, spacing: 8) {
            ForEach(Array(words.enumerated()), id: \.offset) { i, word in
                HStack(spacing: 6) {
                    Text("\(i + 1)")
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                        .frame(minWidth: 22, alignment: .trailing)
                    Text(word)
                        .font(.system(.body, design: .monospaced).weight(.medium))
                        .lineLimit(1)
                        .minimumScaleFactor(0.7)
                }
                .padding(.horizontal, 10)
                .frame(maxWidth: .infinity, minHeight: 44, alignment: .leading)
                .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(Color.primary.opacity(0.06)))
                .accessibilityElement(children: .ignore)
                .accessibilityLabel("\(i + 1), \(word)")
            }
        }
        .privacySensitive()
    }
}

/// Covers the window with an opaque layer while the app is not active and a
/// secret screen is up, so the app-switcher snapshot shows nothing. iOS has no
/// public capture-block API (the Slint app documents the same); this is the
/// part that can be done with public API. macOS blocks capture through the
/// window's sharing type instead.
struct SecureCover: ViewModifier {
    let active: Bool
    @Environment(\.scenePhase) private var phase

    func body(content: Content) -> some View {
        #if os(iOS)
        content.overlay {
            if active && phase != .active {
                Rectangle().fill(.background).ignoresSafeArea()
                    .overlay { Image(systemName: "lock.fill").font(.largeTitle).foregroundStyle(.secondary) }
                    .accessibilityHidden(true)
            }
        }
        #else
        content
        #endif
    }
}

/// `bottomAction` that can step aside (the caller then draws the actions inline).
struct PinnedActions<Action: View>: ViewModifier {
    let pinned: Bool
    @ViewBuilder let action: () -> Action
    func body(content: Content) -> some View {
        if pinned { content.bottomAction(action) } else { content }
    }
}
