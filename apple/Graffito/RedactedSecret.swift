import Foundation

// Foreign-side secrets. `graffito-shell/uniffi.toml` maps the shell's
// `Secret`, `SecretList` and `SecretQrMatrix` onto these types, so every view
// field that holds a secret is one of them and never the generated wire
// record (`SecretText`, `SecretTextList`, `SecretQrData`), which prints its
// contents. Screen code MUST NOT name the wire records:
// `ShellContractTests.testAppSourcesNeverNameTheRawWireTypes` fails if it does.
//
// Protected: `"\(x)"`, `String(describing:)`, `String(reflecting:)`, `dump`,
// `print` and Mirror-based dumps of a value or of a view that contains one all
// show `<redacted>`. Not protected: the plain String returned by `reveal()`,
// and anything a screen does with it (a Text view, a pasteboard, a log line).

public struct RedactedSecret: Sendable, Equatable, Hashable, CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    private let secret: String
    public init(revealing secret: String) { self.secret = secret }
    /// The secret text. Call only where it is shown to the user.
    public func reveal() -> String { secret }
    public var isEmpty: Bool { secret.isEmpty }
    public var description: String { "<redacted>" }
    public var debugDescription: String { "<redacted>" }
    public var customMirror: Mirror { Mirror(self, children: []) }
}

public struct RedactedSecretList: Sendable, Equatable, Hashable, CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    private let secrets: [String]
    public init(revealing secrets: [String]) { self.secrets = secrets }
    public func reveal() -> [String] { secrets }
    public var count: Int { secrets.count }
    public var description: String { "<redacted>" }
    public var debugDescription: String { "<redacted>" }
    public var customMirror: Mirror { Mirror(self, children: []) }
}

/// A QR code that encodes a secret. `width * width == modules.count`.
public struct RedactedSecretQr: Sendable, Equatable, Hashable, CustomStringConvertible, CustomDebugStringConvertible, CustomReflectable {
    public let width: UInt32
    private let dark: [Bool]
    public init(width: UInt32, modules: [Bool]) { self.width = width; self.dark = modules }
    /// Row-major modules, `true` = dark. Call only where the QR is drawn.
    public func reveal() -> [Bool] { dark }
    public var isEmpty: Bool { width == 0 }
    public var description: String { "<redacted>" }
    public var debugDescription: String { "<redacted>" }
    public var customMirror: Mirror { Mirror(self, children: []) }
}
