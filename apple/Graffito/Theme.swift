import SwiftUI

extension Color {
    /// Bitcoin orange #F7931A: used for the primary action and
    /// nothing else; the app tint is the system accent.
    static let bitcoinOrange = Color(red: 247.0 / 255, green: 147.0 / 255, blue: 26.0 / 255)
}

extension View {
    /// The primary action: a filled orange prominent button with a black
    /// label (about 9:1 on #F7931A; white would be about 2.2:1), at least 44
    /// pt tall. iOS uses the 26 glass-prominent style; on macOS glass does not
    /// draw in the driver's in-process render, so it is the classic filled
    /// prominent style there. The deployment target (26.0) needs no gate.
    func primaryButton() -> some View {
        #if os(iOS)
        self.buttonStyle(.glassProminent)
            .tint(.bitcoinOrange)
            .foregroundStyle(.black)
            .controlSize(.large)
            .frame(minHeight: 44)
        #else
        self.buttonStyle(OrangePrimaryButtonStyle())
            .frame(minHeight: 44)
        #endif
    }
}

extension View {
    /// Every button that is not the primary action: bordered, tinted with the
    /// label colour, so the orange stays on the primary action.
    func secondaryButton() -> some View {
        self.buttonStyle(.bordered).tint(.primary).foregroundStyle(.primary)
    }
}

/// Wraps URLs in a plain text in links, so "byteapps.com/..." is tappable.
/// The text itself is never changed.
func linkified(_ text: String) -> AttributedString {
    var out = AttributedString(text)
    guard let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else { return out }
    for m in detector.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
        guard let url = m.url, let range = Range(m.range, in: out) else { continue }
        out[range].link = secureLink(url)
    }
    return out
}

/// The detector reports http for a schemeless match such as
/// "byteapps.com/..."; links here are always https. Other schemes (mailto:)
/// are kept.
func secureLink(_ url: URL) -> URL {
    guard url.scheme == nil || url.scheme?.lowercased() == "http",
          var c = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return url }
    c.scheme = "https"
    return c.url ?? url
}

/// Filled #F7931A capsule with a black label, the same in light and dark and
/// whether or not the window is active (macOS).
struct OrangePrimaryButtonStyle: ButtonStyle {
    @Environment(\.isEnabled) private var isEnabled
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.body.weight(.semibold))
            .foregroundStyle(Color.black)
            .padding(.horizontal, 20)
            .frame(minHeight: 44)
            .background(Capsule().fill(Color.bitcoinOrange))
            .opacity(isEnabled ? (configuration.isPressed ? 0.8 : 1) : 0.4)
            .contentShape(Capsule())
    }
}
