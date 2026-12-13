#if os(macOS) && DEBUG
import AppKit
import Darwin

/// Frames recorded by `.driverID(...)`, in SwiftUI global coordinates
/// (top-left origin, relative to the window content).
@MainActor
enum DriverRegistry {
    /// What is on screen right now: views add themselves on appear and remove
    /// themselves on disappear (only the owner that wrote an entry removes it,
    /// so a new screen's same-named view is not erased by the old one leaving).
    static var entries: [String: (frame: CGRect, value: String?, owner: UUID)] = [:]
    /// Texts shown (see `.driverText`) with how many views show each, for the
    /// `texts` command.
    static var textCounts: [String: Int] = [:]
    /// Virtual tap handlers (see `.driverAction`).
    static var actions: [String: (owner: UUID, run: () -> Void)] = [:]
    static var texts: [String] { textCounts.keys.sorted() }
    static func record(_ id: String, owner: UUID, frame: CGRect, value: String?) {
        entries[id] = (frame, value, owner)
    }
    static func remove(_ id: String, owner: UUID) {
        if entries[id]?.owner == owner { entries[id] = nil }
    }
    static func addText(_ t: String) { textCounts[t, default: 0] += 1 }
    static func removeText(_ t: String) {
        guard let n = textCounts[t] else { return }
        if n <= 1 { textCounts[t] = nil } else { textCounts[t] = n - 1 }
    }
}

/// In-process test host. Debug builds only, and only when
/// GRAFFITO_DRIVER_SOCKET is set. It acts on this app's own window with
/// NSWindow.sendEvent and never posts to the system event stream.
enum DriverServer {
    /// Directory screenshots may be written into, fixed at launch:
    /// GRAFFITO_DRIVER_SHOTS, else a dedicated `<socket path>.shots` directory
    /// (created 0700); never the socket's parent, which may be a shared temp
    /// directory. Symlinks are resolved once here.
    nonisolated(unsafe) static var shotsDir = ""

    static func resolveShotsDir(socketPath: String) -> String {
        let env = ProcessInfo.processInfo.environment
        var dir = env["GRAFFITO_DRIVER_SHOTS"] ?? ""
        if dir.isEmpty { dir = socketPath + ".shots" }
        try? FileManager.default.createDirectory(atPath: dir, withIntermediateDirectories: true,
                                                 attributes: [.posixPermissions: 0o700])
        guard let rp = realpath(dir, nil) else { fatalError("driver: shots dir unusable: \(dir)") }
        defer { free(rp) }
        return String(cString: rp)
    }

    /// The screenshot destination for a client-supplied path, or nil when it
    /// is outside the fixed directory. A relative path is taken relative to
    /// it; any ".." component, an empty path, a symlinked leaf or a symlinked
    /// parent that leaves the directory is refused.
    static func shotURL(_ requested: String, dir: String) -> URL? {
        guard !requested.isEmpty, !requested.contains("\0") else { return nil }
        let comps = requested.split(separator: "/", omittingEmptySubsequences: true)
        if comps.contains("..") || comps.isEmpty { return nil }
        let full = requested.hasPrefix("/") ? requested : dir + "/" + requested
        let parent = (full as NSString).deletingLastPathComponent
        guard let rp = realpath(parent, nil) else { return nil }
        defer { free(rp) }
        let realParent = String(cString: rp)
        guard realParent == dir || realParent.hasPrefix(dir + "/") else { return nil }
        let leaf = (full as NSString).lastPathComponent
        let target = realParent + "/" + leaf
        var st = stat()
        if lstat(target, &st) == 0 && (st.st_mode & S_IFMT) != S_IFREG { return nil }
        return URL(fileURLWithPath: target)
    }

    static func startIfConfigured() {
        guard testHooksEnabled(),
              let path = ProcessInfo.processInfo.environment["GRAFFITO_DRIVER_SOCKET"],
              !path.isEmpty else { return }
        // Accessory apps are not activated at launch, so the app cannot take
        // focus from whatever is frontmost.
        NSApplication.shared.setActivationPolicy(.accessory)
        shotsDir = resolveShotsDir(socketPath: path)
        // Remove a stale socket only: never a regular file or directory.
        var lst = stat()
        if lstat(path, &lst) == 0 {
            guard (lst.st_mode & S_IFMT) == S_IFSOCK else {
                fatalError("driver: \(path) exists and is not a socket; refusing to remove it")
            }
            unlink(path)
        }
        let fd = socket(AF_UNIX, SOCK_STREAM, 0)
        guard fd >= 0 else { fatalError("driver: socket() failed") }
        var addr = sockaddr_un()
        addr.sun_family = sa_family_t(AF_UNIX)
        let cap = MemoryLayout.size(ofValue: addr.sun_path)
        guard path.utf8.count < cap else { fatalError("driver: socket path too long") }
        withUnsafeMutablePointer(to: &addr.sun_path) {
            $0.withMemoryRebound(to: CChar.self, capacity: cap) { _ = strlcpy($0, path, cap) }
        }
        let old = umask(0o177)
        let rc = withUnsafePointer(to: &addr) {
            $0.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        umask(old)
        guard rc == 0, listen(fd, 8) == 0 else {
            fatalError("driver: bind/listen failed: \(String(cString: strerror(errno)))")
        }
        chmod(path, 0o600)
        Thread.detachNewThread {
            while true {
                let c = accept(fd, nil, nil)
                if c < 0 { continue }
                Thread.detachNewThread { serve(c) }
            }
        }
        DispatchQueue.main.async { placeWindows() }
    }

    // MARK: connection handling

    private static func serve(_ c: Int32) {
        var buf = Data()
        var chunk = [UInt8](repeating: 0, count: 4096)
        while true {
            let n = read(c, &chunk, chunk.count)
            if n <= 0 { break }
            buf.append(chunk, count: n)
            while let nl = buf.firstIndex(of: 10) {
                let line = buf[buf.startIndex..<nl]
                buf.removeSubrange(buf.startIndex...nl)
                let req = Data(line)
                var out = Data("{}".utf8)
                var quitting = false
                DispatchQueue.main.sync {
                    MainActor.assumeIsolated {
                        let reply = handle(req)
                        quitting = reply["quitting"] as? Bool == true
                        out = (try? JSONSerialization.data(withJSONObject: reply, options: [.sortedKeys])) ?? out
                    }
                }
                out.append(10)
                out.withUnsafeBytes { _ = write(c, $0.baseAddress, out.count) }
                if quitting {
                    close(c)
                    exit(0)
                }
            }
        }
        close(c)
    }

    @MainActor
    private static func handle(_ line: Data) -> [String: Any] {
        guard let req = (try? JSONSerialization.jsonObject(with: line)) as? [String: Any],
              let cmd = req["cmd"] as? String else { return ["ok": false, "error": "bad request"] }
        switch cmd {
        case "ping":
            let env = ProcessInfo.processInfo.environment
            return ["ok": true, "pid": Int(getpid()), "run_id": env["GRAFFITO_RUN_ID"] ?? "",
                    "active": NSApp.isActive, "windows": NSApp.windows.count,
                    "hooks": testHooksEnabled(), "shots_dir": shotsDir]
        case "tree":
            return ["ok": true, "elements": allElements().map(\.json)]
        case "tap":
            guard let id = req["id"] as? String else { return notFound(req) }
            if let a = DriverRegistry.actions[id] { a.run(); return ["ok": true, "virtual": true] }
            guard let el = find(id) else { return notFound(req) }
            return tap(el)
        case "type":
            guard let id = req["id"] as? String, let text = req["text"] as? String,
                  let el = find(id) else { return notFound(req) }
            return type(el, text, replace: req["replace"] as? Bool ?? false)
        case "value":
            guard let id = req["id"] as? String, let el = find(id) else { return notFound(req) }
            var v = el.value ?? el.label ?? ""
            if let tf = textControl(el) as? NSTextField { v = tf.currentEditor()?.string ?? tf.stringValue }
            return ["ok": true, "id": id, "value": v, "label": el.label ?? ""]
        case "screenshot":
            guard let path = req["path"] as? String else { return ["ok": false, "error": "path required"] }
            guard let url = shotURL(path, dir: shotsDir) else {
                return ["ok": false, "error": "path outside the screenshot directory"]
            }
            return screenshot(url)
        case "axdump":
            guard let w = mainWindow(), let cv = w.contentView else { return ["ok": false] }
            var lines: [String] = []
            func dump(_ o: Any, _ d: Int) {
                guard d < 12, lines.count < 200, let ax = o as? NSAccessibilityProtocol else { return }
                lines.append(String(repeating: " ", count: d) + "\(Swift.type(of: o)) role=\(ax.accessibilityRole()?.rawValue ?? "-") id=\(ax.accessibilityIdentifier() ?? "")")
                for c in ax.accessibilityChildren() ?? [] { dump(c, d + 1) }
            }
            dump(cv, 0)
            return ["ok": true, "lines": lines]
        case "route":
            guard testHooksEnabled() else { return ["ok": false, "error": "test hooks disabled"] }
            let m = AppModel.shared
            return ["ok": true, "route": m.route.slug, "fixture": m.fixtureName ?? "",
                    "accept_mode": m.ui.termsAcceptMode]
        case "dispatched":
            guard testHooksEnabled() else { return ["ok": false, "error": "test hooks disabled"] }
            return ["ok": true, "actions": AppModel.shared.dispatchedDescriptions]
        case "inputs":
            // Fixture mode: the ViewInputs the shell recorded (secrets redacted).
            guard testHooksEnabled() else { return ["ok": false, "error": "test hooks disabled"] }
            return ["ok": true, "inputs": AppModel.shared.inputDescriptions]
        case "state":
            // What a real-mode test needs from the model: never a secret.
            guard testHooksEnabled() else { return ["ok": false, "error": "test hooks disabled"] }
            let m = AppModel.shared
            return ["ok": true, "route": m.route.slug, "status": m.ui.status, "real": m.isReal,
                    "failed": m.failure != nil, "secure": m.secureScreen,
                    "quiz_prompt": m.quiz.quizPrompt, "dice_count": Int(m.ui.diceCount), "dice_ready": m.dice.diceReady,
                    "import_ok": m.importKey.importFeedbackOk, "import_feedback": m.importKey.importFeedback,
                    "trace": m.routeTrace.map(\.slug),
                    "accounts": m.accountPicker.accounts.count, "word_count": m.ui.backupWordList.count]
        case "load_fixture":
            guard testHooksEnabled() else { return ["ok": false, "error": "test hooks disabled"] }
            guard let name = req["name"] as? String else { return ["ok": false, "error": "name required"] }
            do { try AppModel.shared.loadFixture(name) } catch { return ["ok": false, "error": "\(error)"] }
            return ["ok": true, "route": AppModel.shared.route.slug]
        case "appearance":
            switch req["value"] as? String {
            case "light": NSApp.appearance = NSAppearance(named: .aqua)
            case "dark": NSApp.appearance = NSAppearance(named: .darkAqua)
            case "system": NSApp.appearance = nil
            default: return ["ok": false, "error": "value must be light, dark or system"]
            }
            return ["ok": true]
        case "texts":
            // Every label/value the accessibility tree exposes, id or not.
            guard let w = mainWindow(), let cv = w.contentView else { return ["ok": false] }
            var out: [String] = []
            func walk(_ o: Any, _ d: Int) {
                guard d < 40, out.count < 600, let ax = o as? NSAccessibilityProtocol else { return }
                if let l = ax.accessibilityLabel(), !l.isEmpty { out.append(l) }
                if let v = ax.accessibilityValue() as? String, !v.isEmpty { out.append(v) }
                for c in ax.accessibilityChildren() ?? [] { walk(c, d + 1) }
            }
            walk(cv, 0)
            return ["ok": true, "texts": out + DriverRegistry.texts]
        case "windows":
            // Test aid: every window with its frame, so a test can assert that
            // a sheet stayed attached to (inside) its parent. `place` re-runs
            // the start-up placement.
            let vf = NSScreen.main?.visibleFrame ?? .zero
            func f(_ r: NSRect) -> [String: Double] { ["x": r.minX, "y": r.minY, "w": r.width, "h": r.height] }
            return ["ok": true, "screen": f(vf),
                    "windows": NSApp.windows.filter { $0.contentView != nil }.map {
                        ["sheet": $0.isSheet, "attached": $0.sheetParent != nil, "frame": f($0.frame), "visible": $0.isVisible,
                         "sharing": Int($0.sharingType.rawValue), "cls": NSStringFromClass(Swift.type(of: $0))] as [String: Any] }]
        case "place":
            placeWindows()
            return ["ok": true]
        case "press":
            // Test aid: presses a button of the window the driver looks into (the
            // sheet while one is up) by its title, through the accessibility
            // press action: no pointer, no key event, no focus. This is how the
            // buttons of a native alert are driven (they carry no identifier).
            guard let title = req["title"] as? String, let w = mainWindow(), let cv = w.contentView else {
                return ["ok": false, "error": "title required"]
            }
            return press(title, in: w, root: cv)
        case "panel":
            // Test aid: ends the open save/open panel the way its own button does
            // (`cancel(_:)` / `ok(_:)`), without a pointer or a key. A save goes
            // to the folder given as `dir` (a temp folder), never the user's.
            guard let action = req["action"] as? String,
                  let panel = NSApp.windows.compactMap({ $0 as? NSSavePanel }).first else {
                return ["ok": false, "error": "no panel"]
            }
            if action == "ok" {
                guard let dir = req["dir"] as? String else { return ["ok": false, "error": "dir required for ok"] }
                panel.directoryURL = URL(fileURLWithPath: dir, isDirectory: true)
                panel.nameFieldStringValue = (req["name"] as? String) ?? "export-probe.txt"
                // `ok(_:)` is not implemented on the out-of-process panel: end the sheet.
                (panel.sheetParent ?? NSApp.mainWindow)?.endSheet(panel, returnCode: .OK)
            } else { panel.cancel(nil) }
            return ["ok": true]
        case "size":
            // Test aid: a window of a known content size (a restored frame from an
            // earlier run would otherwise decide the screenshots' size).
            guard let w = req["w"] as? Double, let h = req["h"] as? Double, let win = parentWindow() else {
                return ["ok": false, "error": "w, h required"]
            }
            win.setContentSize(NSSize(width: w, height: h))
            placeWindows()
            return ["ok": true, "frame": "\(win.frame)"]
        case "quit":
            return ["ok": true, "quitting": true]
        default:
            return ["ok": false, "error": "unknown cmd \(cmd)"]
        }
    }

    private static func notFound(_ req: [String: Any]) -> [String: Any] {
        ["ok": false, "error": "element not found", "id": req["id"] as? String ?? ""]
    }

    // MARK: elements

    struct Element {
        var id: String
        var role: String
        var frame: CGRect      // window base coordinates (bottom-left origin)
        var label: String?
        var value: String?
        var source: String
        var window: NSWindow
        var json: [String: Any] {
            let h = window.contentView?.bounds.height ?? 0
            return ["id": id, "role": role, "source": source,
                    "frame": ["x": frame.minX, "y": h - frame.maxY, "w": frame.width, "h": frame.height],
                    "label": label ?? "", "value": value ?? ""]
        }
    }

    /// The app's own window, never a sheet. Placement acts on this.
    @MainActor
    private static func parentWindow() -> NSWindow? {
        NSApp.windows.first { $0.contentView != nil && $0.canBecomeKey && !$0.isSheet }
            ?? NSApp.windows.first { $0.contentView != nil && !$0.isSheet }
    }

    /// The window the driver looks into and captures: a sheet (the terms
    /// sheet) is its own window and is the target while it is up.
    @MainActor
    private static func mainWindow() -> NSWindow? {
        let w = parentWindow()
        return w?.attachedSheet ?? w
    }

    @MainActor
    private static func axWalk(_ obj: Any, _ win: NSWindow, _ out: inout [Element], _ depth: Int = 0) {
        guard depth < 40, let ax = obj as? NSAccessibilityProtocol else { return }
        let id = ax.accessibilityIdentifier() ?? ""
        if !id.isEmpty {
            let screen = ax.accessibilityFrame()
            let value = ax.accessibilityValue().map { "\($0)" }
            out.append(Element(id: id, role: ax.accessibilityRole()?.rawValue ?? "",
                               frame: win.convertFromScreen(screen),
                               label: ax.accessibilityLabel(), value: value,
                               source: "ax", window: win))
        }
        for child in ax.accessibilityChildren() ?? [] { axWalk(child, win, &out, depth + 1) }
    }

    /// AX walk first; registry entries fill in whatever the walk did not expose.
    @MainActor
    private static func allElements() -> [Element] {
        guard let win = mainWindow(), let cv = win.contentView else { return [] }
        var out: [Element] = []
        axWalk(cv, win, &out)
        let seen = Set(out.map(\.id))
        for (id, e) in DriverRegistry.entries where !seen.contains(id) {
            // SwiftUI global frame: top-left origin inside the content view.
            let r = cv.isFlipped ? e.frame
                : CGRect(x: e.frame.minX, y: cv.bounds.height - e.frame.maxY,
                         width: e.frame.width, height: e.frame.height)
            out.append(Element(id: id, role: "registry", frame: cv.convert(r, to: nil),
                               label: e.value, value: e.value, source: "registry", window: win))
        }
        return out.sorted { $0.id < $1.id }
    }

    @MainActor
    private static func find(_ id: String) -> Element? { allElements().first { $0.id == id } }

    // MARK: actions

    @MainActor
    private static func tap(_ el: Element) -> [String: Any] {
        let win = el.window
        let p = NSPoint(x: el.frame.midX, y: el.frame.midY)
        func ev(_ t: NSEvent.EventType, _ n: Int) -> NSEvent? {
            NSEvent.mouseEvent(with: t, location: p, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
                               windowNumber: win.windowNumber, context: nil, eventNumber: n,
                               clickCount: 1, pressure: t == .leftMouseUp ? 0 : 1)
        }
        guard let down = ev(.leftMouseDown, 1), let up = ev(.leftMouseUp, 2) else {
            return ["ok": false, "error": "event creation failed"]
        }
        let hit = win.contentView.map { $0.hitTest($0.convert(p, from: nil)) } ?? nil
        win.sendEvent(down)
        RunLoop.current.run(until: Date().addingTimeInterval(0.05))
        win.sendEvent(up)
        RunLoop.current.run(until: Date().addingTimeInterval(0.05))
        return ["ok": true, "hit": hit.map { String(describing: Swift.type(of: $0)) } ?? "none",
                "key": win.isKeyWindow]
    }

    /// The NSTextField under the element's centre. SwiftUI's hit test returns
    /// the hosting view, so search the subview tree by frame instead.
    @MainActor
    private static func textControl(_ el: Element) -> NSView? {
        guard let cv = el.window.contentView else { return nil }
        let p = NSPoint(x: el.frame.midX, y: el.frame.midY)
        func search(_ v: NSView) -> NSView? {
            for sub in v.subviews {
                if let f = search(sub) { return f }
            }
            if v is NSTextField || v is NSTextView, v.convert(v.bounds, to: nil).contains(p) { return v }
            return nil
        }
        return search(cv)
    }

    @MainActor
    private static func type(_ el: Element, _ text: String, replace: Bool = false) -> [String: Any] {
        let win = el.window
        guard let v = textControl(el) else { return ["ok": false, "error": "no text control at element"] }
        guard win.makeFirstResponder(v) else { return ["ok": false, "error": "makeFirstResponder failed"] }
        guard let editor = win.firstResponder as? NSTextView else {
            return ["ok": false, "error": "first responder is not a text editor"]
        }
        if replace { editor.selectAll(nil) }
        editor.insertText(text, replacementRange: NSRange(location: NSNotFound, length: 0))
        return ["ok": true]
    }

    /// Presses the first button whose title or label is `title`.
    @MainActor
    private static func press(_ title: String, in win: NSWindow, root: NSView) -> [String: Any] {
        var found: NSAccessibilityProtocol?
        var titles: [String] = []
        func walk(_ o: Any, _ d: Int) {
            guard found == nil, d < 40, let ax = o as? NSAccessibilityProtocol else { return }
            if ax.accessibilityRole() == .button {
                let t = ax.accessibilityTitle() ?? ax.accessibilityLabel() ?? ""
                if !t.isEmpty { titles.append(t) }
                if t == title { found = ax; return }
            }
            for c in ax.accessibilityChildren() ?? [] { walk(c, d + 1) }
        }
        walk(root, 0)
        guard let el = found else { return ["ok": false, "error": "no button titled \(title)", "buttons": titles] }
        // The press action reports false for some controls that did act; the
        // caller checks the effect (what the shell was sent).
        let pressed = el.accessibilityPerformPress()
        RunLoop.current.run(until: Date().addingTimeInterval(0.1))
        return ["ok": true, "pressed": pressed, "key": win.isKeyWindow]
    }

    @MainActor
    private static func screenshot(_ url: URL) -> [String: Any] {
        guard let win = mainWindow(), let view = win.contentView?.superview ?? win.contentView,
              let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else {
            return ["ok": false, "error": "no window"]
        }
        view.cacheDisplay(in: view.bounds, to: rep)
        let (shot, nSide) = compositeSidebars(base: rep, root: view)
        // Tag the capture sRGB so pixel values match the design colours.
        let srgb = shot.converting(to: .sRGB, renderingIntent: .default) ?? shot
        guard let png = srgb.representation(using: .png, properties: [:]) else {
            return ["ok": false, "error": "png encode failed"]
        }
        if let err = writeNoFollow(png, to: url) { return ["ok": false, "error": err] }
        return ["ok": true, "path": url.path, "w": shot.pixelsWide, "h": shot.pixelsHigh, "sidebars": nSide, "rect": lastSidebarRect]
    }

    /// `cacheDisplay` cannot draw a sidebar column: it sits in an
    /// NSGlassEffectView, which only the compositor renders, so the capture
    /// shows a blank panel. The sidebar's own hosting view draws fine on its
    /// own, so it is rendered separately onto a window-background fill and
    /// composited over the blank panel. (The glass material itself, the
    /// title-bar blur and the traffic lights stay as the in-process render
    /// draws them.)
    @MainActor
    static var lastSidebarRect = ""
    @MainActor
    private static func compositeSidebars(base rep: NSBitmapImageRep, root: NSView) -> (NSBitmapImageRep, Int) {
        var found: [NSView] = []
        func walk(_ v: NSView) {
            // The sidebar column's hosting view: the first NSHostingView under
            // a large NSGlassEffectView (class names are checked by the
            // runtime name, as SwiftUI's own types are private).
            let name = NSStringFromClass(Swift.type(of: v))
            if name.contains("NSGlassEffectView"), v.frame.width > 100, v.frame.height > 300 {
                func firstHost(_ x: NSView) -> NSView? {
                    if NSStringFromClass(Swift.type(of: x)).contains("NSHostingView") { return x }
                    for c in x.subviews { if let h = firstHost(c) { return h } }
                    return nil
                }
                if let h = firstHost(v) { found.append(h) }
                return
            }
            v.subviews.forEach(walk)
        }
        walk(root)
        guard !found.isEmpty,
              let out = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: rep.pixelsWide, pixelsHigh: rep.pixelsHigh,
                                         bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false,
                                         colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0),
              let ctx = NSGraphicsContext(bitmapImageRep: out) else { return (rep, 0) }
        out.size = rep.size
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = ctx
        let scale = CGFloat(rep.pixelsWide) / rep.size.width
        ctx.cgContext.scaleBy(x: scale, y: scale)
        // Sidebar fill and content underneath, then the capture (transparent
        // where the glass column is) over them, so the title bar controls stay.
        for v in found {
            let r = v.convert(v.bounds, to: root)
            lastSidebarRect = "\(r) root=\(root.bounds)"
            v.effectiveAppearance.performAsCurrentDrawingAppearance {
                NSColor.windowBackgroundColor.setFill()
                r.fill()
            }
            if let sub = v.bitmapImageRepForCachingDisplay(in: v.bounds) {
                v.cacheDisplay(in: v.bounds, to: sub)
                sub.draw(in: r, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: false, hints: nil)
            }
        }
        let full = NSRect(origin: .zero, size: rep.size)
        rep.draw(in: full, from: .zero, operation: .sourceOver, fraction: 1, respectFlipped: false, hints: nil)
        NSGraphicsContext.restoreGraphicsState()
        return (out, found.count)
    }

    /// Writes through descriptors, so a path swapped for a symlink after
    /// `shotURL` checked it cannot redirect the write: the parent directory is
    /// opened (no symlink at its last component) and its real path re-checked
    /// against the fixed directory, then the leaf is opened relative to that
    /// descriptor with O_NOFOLLOW and must be a regular file. Returns an error
    /// message, or nil on success.
    private static func writeNoFollow(_ data: Data, to url: URL) -> String? {
        let parent = url.deletingLastPathComponent().path
        let leaf = url.lastPathComponent
        let dfd = open(parent, O_RDONLY | O_DIRECTORY | O_NOFOLLOW)
        guard dfd >= 0 else { return "cannot open screenshot directory" }
        defer { close(dfd) }
        var buf = [CChar](repeating: 0, count: Int(MAXPATHLEN))
        guard fcntl(dfd, F_GETPATH, &buf) == 0 else { return "cannot resolve screenshot directory" }
        let real = String(cString: buf)
        guard real == shotsDir || real.hasPrefix(shotsDir + "/") else {
            return "path outside the screenshot directory"
        }
        let fd = openat(dfd, leaf, O_WRONLY | O_CREAT | O_NOFOLLOW | O_NONBLOCK, 0o600)
        guard fd >= 0 else { return "cannot open screenshot file (errno \(errno))" }
        defer { close(fd) }
        var st = stat()
        guard fstat(fd, &st) == 0, (st.st_mode & S_IFMT) == S_IFREG else {
            return "screenshot target is not a regular file"
        }
        guard ftruncate(fd, 0) == 0 else { return "cannot truncate screenshot file" }
        var off = 0
        let ok: Bool = data.withUnsafeBytes { raw in
            while off < raw.count {
                let n = write(fd, raw.baseAddress! + off, raw.count - off)
                if n < 0 { if errno == EINTR { continue }; return false }
                off += n
            }
            return true
        }
        return ok ? nil : "write failed (errno \(errno))"
    }

    /// Park the window in the bottom-right corner of the main screen, ordered
    /// front without activating the app or making it key.
    @MainActor
    private static func placeWindows(_ attempt: Int = 0) {
        guard let win = parentWindow() else {
            if attempt < 50 { DispatchQueue.main.asyncAfter(deadline: .now() + 0.1) { placeWindows(attempt + 1) } }
            return
        }
        if let vf = NSScreen.main?.visibleFrame {
            win.setFrameOrigin(NSPoint(x: vf.maxX - win.frame.width - 8, y: vf.minY + 8))
        }
        win.orderFrontRegardless()
    }
}
#endif
