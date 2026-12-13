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

/// The shape of a step: phone (compact width) or wide (a Mac window, an iPad).
/// A wide step is one centred column of at most 520 pt with its actions in a row
/// at the bottom of the column; a phone step is full width with the primary
/// action pinned under the content (never over it).
struct StepLayout {
    static let columnWidth: CGFloat = 520
}

extension EnvironmentValues {
    /// True on a Mac and on an iPad in a regular-width window.
    var isWideLayout: Bool {
        #if os(macOS)
        true
        #else
        horizontalSizeClass == .regular
        #endif
    }
}

/// The grouped-list colours, for the screens that lay out their own cards
/// instead of a Form (a card inside a Form row would sit in a second card).
enum GroupedColors {
    static var background: Color {
        #if os(iOS)
        Color(.systemGroupedBackground)
        #else
        Color(nsColor: .windowBackgroundColor)
        #endif
    }
    static var card: Color {
        #if os(iOS)
        Color(.secondarySystemGroupedBackground)
        #else
        Color(nsColor: .controlBackgroundColor)
        #endif
    }
}

/// One button of a step's action row.
struct StepButton {
    var title: String
    var id: String
    var enabled = true
    var action: () -> Void
}

/// The frame every onboarding step shares, so a step is built once and reads as
/// a phone screen on a phone and as a Mac or iPad screen on a wide window:
/// the navigation title (large on a phone), the primary action and, on a wide
/// window, a Back button beside it.
///
/// - phone: the primary action is a prominent button in a bottom safe-area
///   inset, so the content scrolls above it and nothing is hidden behind it.
/// - wide: the content is a column of at most 520 pt, centred; under it a row
///   with the standard-size default button (Return) on the right and Back
///   beside it.
struct StepScaffold<Content: View>: View {
    let model: AppModel
    let title: String
    let primary: StepButton
    /// Wide layouts only: show a Back button beside the primary one.
    var showsBack = true
    @ViewBuilder var content: () -> Content
    @Environment(\.isWideLayout) private var wide
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        content()
            .frame(maxWidth: wide ? StepLayout.columnWidth : .infinity)
            .frame(maxWidth: .infinity)
            // The column sits on the same grouped background as the rest of the window.
            .background(GroupedColors.background.ignoresSafeArea())
            .navigationTitle(title)
            #if os(iOS)
            // A large title does not wrap in a navigation bar: at the accessibility sizes it
            // would be cut ("Your recove..."), so the inline title is used there.
            .navigationBarTitleDisplayMode(wide || typeSize.isAccessibilitySize ? .inline : .large)
            #endif
            .safeAreaInset(edge: .bottom, spacing: 0) {
                if wide { wideActions } else { phoneAction }
            }
    }

    private var phoneAction: some View {
        Button(action: primary.action) {
            Text(primary.title).frame(maxWidth: .infinity)
        }
        .primaryButton()
        .disabled(!primary.enabled)
        .driverID(primary.id)
        // A pinned button must not eat the screen at the accessibility sizes:
        // its label stops growing at xxxLarge (still large).
        .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
        .padding(.horizontal)
        .padding(.bottom, 8)
        .padding(.top, 4)
        .frame(maxWidth: .infinity)
        // Scrolled content must not show through behind the pinned button.
        .background(.bar)
    }

    private var wideActions: some View {
        HStack(spacing: 12) {
            Spacer(minLength: 0)
            if showsBack {
                Button("Back") { model.dispatch(.ui(.navBack)) }
                    .secondaryButton()
                    .keyboardShortcut(.cancelAction)
                    .driverID("ui.nav-back")
            }
            Button(primary.title, action: primary.action)
                .primaryButton()
                .keyboardShortcut(.defaultAction)
                .disabled(!primary.enabled)
                .driverID(primary.id)
        }
        .frame(maxWidth: StepLayout.columnWidth)
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity)
    }
}

extension View {
    /// A readable column for macOS windows and iPad widths; phones fill it.
    func readableColumn(_ width: CGFloat = 640) -> some View {
        frame(maxWidth: width).frame(maxWidth: .infinity)
    }
}

/// The recovery words as numbered cells, numbered DOWN the columns (1 to 6 in
/// the first of four columns, 7 to 12 in the second, ...): 3 columns on a
/// phone, 4 on a Mac or iPad, 1 at the accessibility sizes. The one custom view
/// of the backup screen: no native control shows a numbered grid. Each cell is
/// one accessibility element ("1, abandon") so VoiceOver reads the phrase in
/// order; nothing here logs or copies the words.
struct WordGrid: View {
    let words: [String]
    @Environment(\.dynamicTypeSize) private var typeSize
    @Environment(\.isWideLayout) private var wide

    static func columns(wide: Bool, accessibility: Bool) -> Int {
        if accessibility { return 1 }
        return wide ? 4 : 3
    }

    /// The word index shown at `row`, `column` when numbering runs down the columns.
    static func index(row: Int, column: Int, rows: Int) -> Int { column * rows + row }

    var body: some View {
        let cols = Self.columns(wide: wide, accessibility: typeSize.isAccessibilitySize)
        let rows = (words.count + cols - 1) / cols
        Grid(alignment: .leading, horizontalSpacing: 8, verticalSpacing: 8) {
            ForEach(0..<rows, id: \.self) { r in
                GridRow {
                    ForEach(0..<cols, id: \.self) { c in
                        let i = Self.index(row: r, column: c, rows: rows)
                        if i < words.count { cell(i) } else { Color.clear.frame(height: 1) }
                    }
                }
            }
        }
        .privacySensitive()
    }

    private func cell(_ i: Int) -> some View {
        HStack(spacing: 5) {
            Text("\(i + 1)")
                .font(.footnote.monospacedDigit())
                .foregroundStyle(.secondary)
            Text(words[i])
                .font(.body)
                .lineLimit(1)
                .minimumScaleFactor(0.6)
        }
        .padding(.horizontal, 8)
        .frame(maxWidth: .infinity, minHeight: 36, alignment: .leading)
        .background(RoundedRectangle(cornerRadius: 10, style: .continuous).fill(.quaternary))
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("\(i + 1), \(words[i])")
    }
}

/// A warning on an amber card: #FFF4E5 with #7A4100 text in light mode, and a
/// dark amber (#3D2A12 with #FFD9A3) in dark mode, both above 7:1. 16 pt corners.
struct AmberCallout: View {
    let text: String
    @Environment(\.colorScheme) private var scheme

    private var background: Color {
        scheme == .dark ? Color(red: 0x3D / 255, green: 0x2A / 255, blue: 0x12 / 255)
                        : Color(red: 0xFF / 255, green: 0xF4 / 255, blue: 0xE5 / 255)
    }
    private var foreground: Color {
        scheme == .dark ? Color(red: 0xFF / 255, green: 0xD9 / 255, blue: 0xA3 / 255)
                        : Color(red: 0x7A / 255, green: 0x41 / 255, blue: 0x00 / 255)
    }

    var body: some View {
        Text(text)
            .font(.subheadline)
            .foregroundStyle(foreground)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(14)
            .background(background, in: RoundedRectangle(cornerRadius: 16, style: .continuous))
            .accessibilityElement(children: .combine)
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
