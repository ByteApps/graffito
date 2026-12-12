import SwiftUI

extension Color {
    /// Bitcoin orange #F7931A: the tint, used for the primary action and
    /// little else.
    static let bitcoinOrange = Color(red: 247.0 / 255, green: 147.0 / 255, blue: 26.0 / 255)
}

extension View {
    /// The primary action: glass prominent, orange, at least 44 pt tall.
    /// Glass is the iOS/macOS 26 control layer (`glassProminent`), which the
    /// deployment target (26.0) always has, so no availability gate is needed.
    func primaryButton() -> some View {
        self.buttonStyle(.glassProminent)
            .tint(.bitcoinOrange)
            .controlSize(.large)
            .frame(minHeight: 44)
    }
}

/// Wraps URLs in a plain text in links, so "byteapps.com/..." is tappable.
/// The text itself is never changed.
func linkified(_ text: String) -> AttributedString {
    var out = AttributedString(text)
    guard let detector = try? NSDataDetector(types: NSTextCheckingResult.CheckingType.link.rawValue) else { return out }
    for m in detector.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
        guard let url = m.url, let range = Range(m.range, in: out) else { continue }
        out[range].link = url
    }
    return out
}
