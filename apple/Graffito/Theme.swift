import SwiftUI

extension View {
    /// The primary action: the system prominent button in the default tint
    /// (system accent; no custom colour anywhere). Large on iOS so it is a
    /// full-size touch target; the standard size on a Mac window.
    @ViewBuilder
    func primaryButton() -> some View {
        #if os(iOS)
        self.buttonStyle(.borderedProminent).controlSize(.large)
        #else
        self.buttonStyle(.borderedProminent)
        #endif
    }

    /// Every button that is not the primary action: the system bordered style.
    @ViewBuilder
    func secondaryButton() -> some View {
        #if os(iOS)
        self.buttonStyle(.bordered).controlSize(.large)
        #else
        self.buttonStyle(.bordered)
        #endif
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
