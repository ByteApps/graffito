import Foundation
import Darwin

/// AppDriver over the Mac app's driver socket (apple/Graffito/DriverServer.swift,
/// commands ping, tree, tap, type, value, screenshot, quit). The socket sits
/// inside the app process and acts on its own window, so nothing here touches
/// the real pointer, keyboard or focus.
///
/// What the socket can do today: tap/type/value/screenshot by accessibility
/// identifier. It has no route, modal, `cb:` log or hook commands yet, so
/// those report `unsupported` and the runner says so instead of passing.
/// The spike app has no fixture screens either; the real-mode app will need
/// `route`, `modals` and `cb` commands (and the hooks) added to the host.
final class MacSocketDriver: AppDriver {
    let path: String
    init(socketPath: String) { path = socketPath }

    /// One request, one reply line.
    func send(_ req: [String: Any], timeout: TimeInterval = 15) throws -> [String: Any] {
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { throw DriverError.failed("socket()") }
        defer { close(fd) }
        var tv = timeval(tv_sec: Int(timeout), tv_usec: 0)
        setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, socklen_t(MemoryLayout<timeval>.size))
        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let cap = MemoryLayout.size(ofValue: addr.sun_path)
        guard path.utf8.count < cap else { throw DriverError.failed("socket path too long") }
        withUnsafeMutablePointer(to: &addr.sun_path) {
            $0.withMemoryRebound(to: CChar.self, capacity: cap) { _ = strlcpy($0, path, cap) }
        }
        let rc = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { connect(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size)) }
        }
        guard rc == 0 else { throw DriverError.failed("connect \(path): \(String(cString: strerror(errno)))") }
        var line = try JSONSerialization.data(withJSONObject: req)
        line.append(10)
        let written = line.withUnsafeBytes { write(fd, $0.baseAddress, line.count) }
        guard written == line.count else { throw DriverError.failed("write") }
        var buf = Data()
        var chunk = [UInt8](repeating: 0, count: 65536)
        while !buf.contains(10) {
            let n = read(fd, &chunk, chunk.count)
            if n <= 0 { break }
            buf.append(chunk, count: n)
        }
        guard let obj = try? JSONSerialization.jsonObject(with: buf) as? [String: Any] else { throw DriverError.failed("no reply") }
        return obj
    }

    private func ok(_ req: [String: Any]) throws -> [String: Any] {
        let r = try send(req)
        if r["ok"] as? Bool != true { throw DriverError.failed("\(req["cmd"] ?? "?"): \(r["error"] ?? "failed")") }
        return r
    }

    func prepare(_ pre: FlowPreconditions) throws {
        _ = try ok(["cmd": "ping"])
        if pre.fixture != nil || pre.freshIdentity { throw DriverError.unsupported("the spike app has no fixture or identity state") }
    }
    func tap(_ id: String, args: [String: String]) throws {
        // The socket's tap carries no payload; passing a step that needs args
        // would silently tap without them.
        if !args.isEmpty { throw DriverError.unsupported("driver socket tap has no args (\(id) needs \(args.keys.sorted()))") }
        _ = try ok(["cmd": "tap", "id": id])
    }
    func typeText(_ id: String, _ text: String) throws { _ = try ok(["cmd": "type", "id": id, "text": text]) }
    func key(_ name: String) throws { throw DriverError.unsupported("driver socket has no key command") }
    func waitFor(_ id: String, timeoutMs: UInt64) throws {
        let deadline = Date().addingTimeInterval(Double(timeoutMs) / 1000)
        while true {
            if let r = try? send(["cmd": "value", "id": id]), r["ok"] as? Bool == true { return }
            if Date() >= deadline { throw DriverError.failed("\(id) did not appear") }
            Thread.sleep(forTimeInterval: 0.1)
        }
    }
    func textOf(_ id: String) throws -> String { try ok(["cmd": "value", "id": id])["value"] as? String ?? "" }
    func route() throws -> String { throw DriverError.unsupported("driver socket has no route command") }
    func openModals() throws -> [String] { throw DriverError.unsupported("driver socket has no modals command") }
    func cbLines() throws -> [String] { throw DriverError.unsupported("driver socket has no cb: log command") }
    func screenshot(_ name: String) throws { _ = try ok(["cmd": "screenshot", "path": "\(name).png"]) }
    func hook(_ name: String, args: [String: String]) throws { throw DriverError.unsupported("hook \(name): the app host has no hook command") }
}
