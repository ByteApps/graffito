import Foundation

// Flow specs (graffito-shell/flows/*.json), the AppDriver protocol and a
// runner. Foundation only, no XCTest and no app types, so this one file can
// be compiled into an XCUITest target later (iOS) and is used today by the
// unit tests and the Mac socket driver. Contract:
// docs/plans/native-ui-contracts.md, "Contract 4". Mirrors
// graffito-flows (Rust) and FlowSpec.kt (Android).

struct FlowStep: Decodable, Equatable {
    var kind: String
    var id: String?
    var text: String?
    var name: String?
    var timeoutMs: UInt64?
    var equals: String?
    var contains: String?
    var nonEmpty: Bool?
    var linePattern: String?
    var newInNative: Bool?
    var reason: String?
    var route: String?
    var modal: String?
    var args: [String: String]?
    var table: String?
    var steps: [FlowStep]?
    var todo: String?
    var note: String?

    enum CodingKeys: String, CodingKey {
        case kind, id, text, name, equals, contains, reason, route, modal, args, table, steps, todo, note
        case timeoutMs = "timeout_ms"
        case nonEmpty = "non_empty"
        case linePattern = "line_pattern"
        case newInNative = "new_in_native"
    }

    /// Every string field, for `${column}` substitution.
    fileprivate mutating func substitute(_ row: [String: String]) {
        func sub(_ s: String?) -> String? {
            guard var s else { return nil }
            for (k, v) in row { s = s.replacingOccurrences(of: "${\(k)}", with: v) }
            return s
        }
        id = sub(id); text = sub(text); name = sub(name); equals = sub(equals)
        contains = sub(contains); linePattern = sub(linePattern); reason = sub(reason)
        route = sub(route); modal = sub(modal); todo = sub(todo); note = sub(note)
        if let a = args { args = a.mapValues { sub($0)! } }
        if var inner = steps {
            for i in inner.indices { inner[i].substitute(row) }
            steps = inner
        }
    }
}

struct FlowPreconditions: Decodable, Equatable {
    var fixture: String?
    var freshIdentity: Bool
    var node: Bool
    var network: String
    var note: String?
    enum CodingKeys: String, CodingKey {
        case fixture, node, network, note
        case freshIdentity = "fresh_identity"
    }
}

struct FlowSpec: Decodable, Equatable {
    var id: String
    var title: String
    var preconditions: FlowPreconditions
    var tables: [String: [[String: String]]]?
    var steps: [FlowStep]

    static func load(_ url: URL) throws -> FlowSpec {
        try JSONDecoder().decode(FlowSpec.self, from: Data(contentsOf: url))
    }

    /// Steps with every `repeat` expanded.
    func expanded() throws -> [FlowStep] {
        func expand(_ steps: [FlowStep]) throws -> [FlowStep] {
            var out: [FlowStep] = []
            for s in steps {
                guard s.kind == "repeat" else { out.append(s); continue }
                guard let t = s.table, let rows = tables?[t] else { throw DriverError.failed("unknown table \(s.table ?? "?")") }
                for row in rows {
                    var body = s.steps ?? []
                    for i in body.indices { body[i].substitute(row) }
                    out += try expand(body)
                }
            }
            return out
        }
        return try expand(steps)
    }
}

enum DriverError: Error, Equatable {
    case unsupported(String)
    case failed(String)
}

/// One way of operating an app by accessibility identifier.
protocol AppDriver {
    func prepare(_ pre: FlowPreconditions) throws
    func tap(_ id: String, args: [String: String]) throws
    func typeText(_ id: String, _ text: String) throws
    func key(_ name: String) throws
    func waitFor(_ id: String, timeoutMs: UInt64) throws
    func textOf(_ id: String) throws -> String
    /// Kebab-case route name.
    func route() throws -> String
    /// Kebab-case modal names without the `modal-` prefix.
    func openModals() throws -> [String]
    /// Every `cb:` line so far, without the prefix. CUMULATIVE across
    /// relaunches (a relaunch appends, never restarts); the runner still
    /// resets its mark if the log comes back shorter.
    func cbLines() throws -> [String]
    func screenshot(_ name: String) throws
    func hook(_ name: String, args: [String: String]) throws
}

enum StepStatus: Equatable {
    case pass
    case unsupported(String)
    case todo(String)
    case fail(String)
}

struct FlowReport {
    var flow: String
    var results: [(index: Int, kind: String, status: StepStatus)] = []
    var failedAt: Int?
    func count(_ f: (StepStatus) -> Bool) -> Int { results.filter { f($0.status) }.count }
    var passed: Int { count { $0 == .pass } }
    var unsupported: Int { count { if case .unsupported = $0 { return true }; return false } }
    var todo: Int { count { if case .todo = $0 { return true }; return false } }
}

enum Flows {
    /// `*` matches any run of characters.
    static func glob(_ pattern: String, _ text: String) -> Bool {
        let p = Array(pattern), t = Array(text)
        var dp = [[Bool]](repeating: [Bool](repeating: false, count: t.count + 1), count: p.count + 1)
        dp[0][0] = true
        if p.isEmpty { return t.isEmpty }
        for i in 1...p.count {
            if p[i - 1] == "*" { dp[i][0] = dp[i - 1][0] }
            if t.isEmpty { continue }
            for j in 1...t.count {
                dp[i][j] = p[i - 1] == "*" ? (dp[i - 1][j] || dp[i][j - 1]) : (dp[i - 1][j - 1] && p[i - 1] == t[j - 1])
            }
        }
        return dp[p.count][t.count]
    }

    /// True if `id` is in the generated list, literally or as an instance of
    /// a `<n>` / `<key>` pattern.
    static func isKnown(_ known: [String], _ id: String) -> Bool {
        if known.contains(id) { return true }
        let ip = id.split(separator: ".", omittingEmptySubsequences: false)
        return known.filter { $0.contains("<") }.contains { pattern in
            let pp = pattern.split(separator: ".", omittingEmptySubsequences: false)
            guard pp.count == ip.count else { return false }
            return zip(pp, ip).allSatisfy { p, i in
                switch p {
                case "<n>": return !i.isEmpty && i.allSatisfy(\.isASCII) && i.allSatisfy(\.isNumber)
                case "<key>": return !i.isEmpty && i.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || $0 == "-" || $0 == "_") }
                default: return p == i
                }
            }
        }
    }

    static func kebab(_ camel: String) -> String {
        var out = ""
        var prevLower = false
        for c in camel {
            if c.isUppercase {
                if prevLower { out.append("-") }
                out.append(contentsOf: c.lowercased())
                prevLower = false
            } else {
                out.append(c)
                prevLower = c.isLowercase || c.isNumber
            }
        }
        return out
    }

    static func run(_ flow: FlowSpec, on d: AppDriver, vars: [String: String] = [:]) -> FlowReport {
        var report = FlowReport(flow: flow.id)
        let steps: [FlowStep]
        do { steps = try flow.expanded() } catch {
            report.results.append((0, "repeat", .fail("\(error)")))
            report.failedAt = 0
            return report
        }
        var tainted: String?
        do { try d.prepare(flow.preconditions) }
        catch DriverError.unsupported(let r) { tainted = "precondition: \(r)" }
        catch {
            report.results.append((0, "prepare", .fail("\(error)")))
            report.failedAt = 0
            return report
        }
        var mark = 0
        for (i, s) in steps.enumerated() {
            let status: StepStatus
            if let t = s.todo {
                if ["tap", "type", "key", "hook"].contains(s.kind), tainted == nil { tainted = "todo step \(i)" }
                status = .todo(t)
            } else if let t = tainted {
                status = .unsupported("depends on an earlier unsupported step (\(t))")
            } else {
                do { try exec(s, d, vars, &mark); status = .pass }
                catch DriverError.unsupported(let r) { tainted = "step \(i): \(r)"; status = .unsupported(r) }
                catch DriverError.failed(let m) { status = .fail(m) }
                catch { status = .fail("\(error)") }
            }
            report.results.append((i, s.kind, status))
            if case .fail = status { report.failedAt = i; break }
        }
        return report
    }

    private static func exec(_ s: FlowStep, _ d: AppDriver, _ vars: [String: String], _ mark: inout Int) throws {
        let id = s.id ?? ""
        func bad(_ m: String) -> DriverError { .failed(m) }
        switch s.kind {
        case "tap": mark = (try? d.cbLines().count) ?? mark; try d.tap(id, args: s.args ?? [:])
        case "type":
            mark = (try? d.cbLines().count) ?? mark
            var text = s.text ?? ""
            for (k, v) in vars { text = text.replacingOccurrences(of: "$\(k)", with: v) }
            try d.typeText(id, text)
        case "key": mark = (try? d.cbLines().count) ?? mark; try d.key(s.name ?? "")
        case "wait_for": try d.waitFor(id, timeoutMs: s.timeoutMs ?? 5000)
        case "expect_text":
            let got = try d.textOf(id)
            if let w = s.equals, got != w { throw bad("\(id): expected \(w), got \(got)") }
            if let w = s.contains, !got.contains(w) { throw bad("\(id): expected to contain \(w), got \(got)") }
            if s.nonEmpty == true, got.isEmpty { throw bad("\(id): expected text, got empty") }
        case "expect_cb":
            let pat = s.linePattern ?? ""
            let deadline = Date().addingTimeInterval(Double(s.timeoutMs ?? 5000) / 1000)
            while true {
                let lines = try d.cbLines()
                if lines.count < mark { mark = 0 }  // the log restarted (relaunch)
                if lines.dropFirst(mark).contains(where: { glob(pat, $0) }) { return }
                if Date() >= deadline { throw bad("no cb: line matching \(pat) since the last action") }
                Thread.sleep(forTimeInterval: 0.05)
            }
        case "expect_route":
            let got = try d.route()
            if got != s.route { throw bad("route: expected \(s.route ?? "?"), got \(got)") }
        case "expect_modal":
            let got = try d.openModals()
            if !got.contains(s.modal ?? "") { throw bad("modal \(s.modal ?? "?") not open (open: \(got))") }
        case "screenshot": try d.screenshot(s.name ?? "")
        case "hook": mark = (try? d.cbLines().count) ?? mark; try d.hook(s.name ?? "", args: s.args ?? [:])
        default: throw bad("unknown step kind \(s.kind)")
        }
    }
}

/// Fixtures that are a state of a route, not a route of their own. The one
/// place the tests list them.
let stateVariantFixtures: Set<String> = [
    "terms-accept", "onboarding-saved-key", "quiz-one-wrong", "import-key-valid",
    "import-key-invalid", "account-picker-switch", "account-picker-loading",
]

/// The fixtures that are one per route (the 28 screens).
func routeFixtureNames() -> [String] {
    fixtureNames().filter { !$0.hasPrefix("modal-") && !stateVariantFixtures.contains($0) }
}
