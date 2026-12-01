// Drives one macOS app from outside: the Accessibility tree, presses, real
// clicks and keys, window captures' QR codes. The installed-app checks
// (ci-installed-macos.sh, keychain-launch-check.sh) compile it on the runner.
// GPUI builds its tree only after a client asks, so a first read waits.
import AppKit
import ApplicationServices
import Vision

let usage = """
ax trusted                    exit 0 when Accessibility and posted events work
ax tree PID                   every element of the app's windows
ax wait PID TEXT SECONDS [ROLE]  until an element's text matches the regex
ax press PID TEXT [ROLE] [WITHIN]  AXPress the first match, inside the first
                              element matching WITHIN
ax click PID TEXT [ROLE]      a real click on the first match
ax page PID                   a real click on the document's lower left
ax menu PID MENU ITEM         press a menu bar item, named exactly
ax front PID                  make the app frontmost
ax key CODE [cmd,alt,shift]   a real key press
ax windows [PID|OWNER]        on-screen windows: id, owner, layer, bounds
ax prompts                    the system's prompt windows; exit 1 with none
ax asked PID [locked]         what asks the user something; exit 0 when nothing,
                              1 with each one printed, 2 when unreadable;
                              locked: the bar saying so is a notice
ax qr FILE.png                the QR code in a capture
ax ocr FILE.png               the text in a capture
"""

func fail(_ s: String, _ code: Int32 = 1) -> Never {
    FileHandle.standardError.write((s + "\n").data(using: .utf8)!)
    exit(code)
}
func copy(_ e: AXUIElement, _ a: String) -> CFTypeRef? {
    var v: CFTypeRef?
    return AXUIElementCopyAttributeValue(e, a as CFString, &v) == .success ? v : nil
}
func str(_ e: AXUIElement, _ a: String) -> String {
    guard let v = copy(e, a) else { return "" }
    return (v as? String) ?? (v as? NSNumber)?.stringValue ?? ""
}
func role(_ e: AXUIElement) -> String { str(e, kAXRoleAttribute) }
func children(_ e: AXUIElement) -> [AXUIElement] { (copy(e, kAXChildrenAttribute) as? [AXUIElement]) ?? [] }
func frame(_ e: AXUIElement) -> CGRect? {
    var p = CGPoint.zero, s = CGSize.zero
    guard let pv = copy(e, kAXPositionAttribute), let sv = copy(e, kAXSizeAttribute) else { return nil }
    AXValueGetValue(pv as! AXValue, .cgPoint, &p)
    AXValueGetValue(sv as! AXValue, .cgSize, &s)
    return CGRect(origin: p, size: s)
}
func texts(_ e: AXUIElement) -> [String] {
    [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute].map { str(e, $0) }.filter { !$0.isEmpty }
}
func app(_ pid: String) -> AXUIElement {
    guard let p = Int32(pid) else { fail("not a process: \(pid)", 2) }
    let a = AXUIElementCreateApplication(p)
    AXUIElementSetMessagingTimeout(a, 10)
    // Answers "unsupported", yet wakes GPUI's tree.
    AXUIElementSetAttributeValue(a, "AXManualAccessibility" as CFString, kCFBooleanTrue)
    return a
}
/// The app's windows and everything in them, each with its depth.
func elements(_ a: AXUIElement, under top: [AXUIElement]? = nil) -> [(e: AXUIElement, depth: Int)] {
    var out: [(e: AXUIElement, depth: Int)] = []
    func walk(_ e: AXUIElement, _ depth: Int) {
        out.append((e, depth))
        if depth < 40 { children(e).forEach { walk($0, depth + 1) } }
    }
    (top ?? copy(a, kAXWindowsAttribute) as? [AXUIElement] ?? []).forEach { walk($0, 0) }
    return out
}
/// As `elements`, but nil when any part could not be read.
func readableElements(_ a: AXUIElement) -> [(e: AXUIElement, depth: Int)]? {
    var out: [(e: AXUIElement, depth: Int)] = []
    func read(_ e: AXUIElement, _ attribute: String) -> [AXUIElement]? {
        var v: CFTypeRef?
        switch AXUIElementCopyAttributeValue(e, attribute as CFString, &v) {
        case .success: return (v as? [AXUIElement]) ?? []
        case .noValue, .attributeUnsupported: return []
        default: return nil
        }
    }
    func walk(_ e: AXUIElement, _ depth: Int) -> Bool {
        out.append((e, depth))
        guard let below = read(e, kAXChildrenAttribute) else { return false }
        return depth >= 40 || below.allSatisfy { walk($0, depth + 1) }
    }
    guard let windows = read(a, kAXWindowsAttribute), windows.allSatisfy({ walk($0, 0) }) else { return nil }
    return out
}
func matches(_ s: String, _ regex: String) -> Bool { s.range(of: regex, options: .regularExpression) != nil }
func find(_ a: AXUIElement, _ regex: String, _ wanted: String?, _ within: String? = nil) -> AXUIElement? {
    var top: [AXUIElement]?
    if let within {
        guard let outer = find(a, within, nil) else { return nil }
        top = [outer]
    }
    return elements(a, under: top).map(\.e).first { e in
        (wanted == nil || role(e) == wanted) && texts(e).contains { matches($0, regex) }
    }
}
func waitFor(_ a: AXUIElement, _ regex: String, _ seconds: Double, _ wanted: String?, _ within: String? = nil) -> AXUIElement? {
    let end = Date().addingTimeInterval(seconds)
    repeat {
        if let e = find(a, regex, wanted, within) { return e }
        Thread.sleep(forTimeInterval: 0.3)
    } while Date() < end
    return nil
}
func line(_ e: AXUIElement, _ depth: Int = 0) -> String {
    let f = frame(e).map { " [\(Int($0.minX)),\(Int($0.minY)) \(Int($0.width))x\(Int($0.height))]" } ?? ""
    let t = texts(e).map { " \"\($0.prefix(160).replacingOccurrences(of: "\n", with: " "))\"" }.joined()
    return String(repeating: "  ", count: depth) + role(e) + t + f
}
func click(_ p: CGPoint) {
    for (type, pause) in [(CGEventType.mouseMoved, 0.2), (.leftMouseDown, 0.1), (.leftMouseUp, 0.3)] {
        let e = CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: p, mouseButton: .left)
        // Else the session's modifiers, as an earlier run of `key` left them.
        e?.flags = []
        e?.post(tap: .cghidEventTap)
        Thread.sleep(forTimeInterval: pause)
    }
}
struct Shown { let id: Int, owner: String, pid: Int, layer: Int, bounds: String }
func shownWindows() -> [Shown] {
    guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] else {
        fail("the window list is unreadable", 2)
    }
    return list.map { w in
        let b = w[kCGWindowBounds as String] as? [String: CGFloat] ?? [:]
        return Shown(
            id: w[kCGWindowNumber as String] as? Int ?? 0, owner: w[kCGWindowOwnerName as String] as? String ?? "",
            pid: w[kCGWindowOwnerPID as String] as? Int ?? 0, layer: w[kCGWindowLayer as String] as? Int ?? 0,
            bounds: "\(Int(b["X"] ?? 0)),\(Int(b["Y"] ?? 0)) \(Int(b["Width"] ?? 0))x\(Int(b["Height"] ?? 0))")
    }
}
func describe(_ w: Shown) -> String { "\(w.id)\t\(w.owner)\t\(w.layer)\t\(w.bounds)" }
/// Who shows macOS's own prompts: Gatekeeper, the Keychain, Touch ID, alerts,
/// privacy consents.
let promptOwners = ["CoreServicesUIAgent", "SecurityAgent", "coreautha", "UserNotificationCenter", "universalAccessAuthWarn"]

let args = Array(CommandLine.arguments.dropFirst())
func arg(_ i: Int) -> String {
    guard i < args.count else { fail(usage, 2) }
    return args[i]
}
func optional(_ i: Int) -> String? { i < args.count ? args[i] : nil }

switch args.first {
case "trusted":
    exit(AXIsProcessTrusted() && CGPreflightPostEventAccess() ? 0 : 1)
case "tree":
    let all = elements(app(arg(1)))
    all.forEach { print(line($0.e, $0.depth)) }
    exit(all.isEmpty ? 1 : 0)
case "wait":
    guard let e = waitFor(app(arg(1)), arg(2), Double(arg(3)) ?? 10, optional(4)) else { fail("no \(arg(2))") }
    print(line(e))
case "press":
    guard let e = waitFor(app(arg(1)), arg(2), 15, optional(3), optional(4)) else { fail("no \(arg(2)) to press") }
    guard AXUIElementPerformAction(e, kAXPressAction as CFString) == .success else { fail("can't press \(line(e))") }
case "click":
    guard let e = waitFor(app(arg(1)), arg(2), 15, optional(3)), let f = frame(e) else { fail("no \(arg(2)) to click") }
    click(CGPoint(x: f.midX, y: f.midY))
case "page":
    // No text, card or panel is there.
    guard let w = (copy(app(arg(1)), kAXWindowsAttribute) as? [AXUIElement])?.first, let f = frame(w) else { fail("no window") }
    click(CGPoint(x: f.minX + 300, y: f.maxY - 120))
case "menu":
    guard let bar = copy(app(arg(1)), kAXMenuBarAttribute) else { fail("no menu bar") }
    var at = bar as! AXUIElement
    for name in [arg(2), arg(3)] {
        // Direct items only: the Apple menu's Recent Items names apps too.
        let below = children(at).flatMap { role($0) == kAXMenuRole ? children($0) : [$0] }
        guard let next = below.first(where: { str($0, kAXTitleAttribute) == name }) else { fail("no menu item \(name)") }
        at = next
    }
    guard AXUIElementPerformAction(at, kAXPressAction as CFString) == .success else { fail("can't press \(arg(3))") }
case "front":
    AXUIElementSetAttributeValue(app(arg(1)), kAXFrontmostAttribute as CFString, kCFBooleanTrue)
    Thread.sleep(forTimeInterval: 0.5)
    // Keys go to whoever is in front: never type into another app.
    guard let front = NSWorkspace.shared.frontmostApplication, String(front.processIdentifier) == arg(1) else {
        fail("not in front: \(NSWorkspace.shared.frontmostApplication?.localizedName ?? "nothing") is")
    }
case "key":
    guard let code = CGKeyCode(arg(1)) else { fail("not a key code: \(arg(1))", 2) }
    var flags: CGEventFlags = []
    for f in (optional(2) ?? "").split(separator: ",") {
        switch f {
        case "cmd": flags.insert(.maskCommand)
        case "alt": flags.insert(.maskAlternate)
        case "shift": flags.insert(.maskShift)
        default: fail("not a modifier: \(f)", 2)
        }
    }
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down)
        e?.flags = flags
        e?.post(tap: .cghidEventTap)
        Thread.sleep(forTimeInterval: 0.05)
    }
    // Let the modifiers go, for what comes next.
    let released = CGEvent(source: nil)
    released?.type = .flagsChanged
    released?.flags = []
    released?.post(tap: .cghidEventTap)
    Thread.sleep(forTimeInterval: 0.5)
case "windows":
    shownWindows().filter { w in optional(1).map { w.owner == $0 || String(w.pid) == $0 } ?? true }.forEach { print(describe($0)) }
case "prompts":
    let shown = shownWindows().filter { promptOwners.contains($0.owner) }
    shown.forEach { print(describe($0)) }
    exit(shown.isEmpty ? 1 : 0)
case "asked":
    let pid = arg(1), a = app(pid)
    // The tree is there once a window's content is.
    guard waitFor(a, "^Settings$", 20, kAXButtonRole) != nil else { fail("the window's content is unreadable", 2) }
    let shown = shownWindows()
    var asked = shown.filter { promptOwners.contains($0.owner) }.map { "macOS asks: \(describe($0))" }
    // Layer 25 is the menu bar item.
    let windows = shown.filter { String($0.pid) == pid && $0.layer != 25 }
    if windows.count != 1 { asked.append("mdoc shows \(windows.count) windows: \(windows.map(describe))") }
    // An element may vanish mid-read; a tree that stays unreadable is no proof.
    var all: [(e: AXUIElement, depth: Int)]?
    for _ in 1...5 where all == nil {
        all = readableElements(a)
        if all == nil { Thread.sleep(forTimeInterval: 0.5) }
    }
    guard let all else { fail("part of the window's content is unreadable", 2) }
    for (e, depth) in all {
        let r = role(e), t = texts(e)
        if depth > 0 && (r == kAXWindowRole || r == kAXSheetRole) { asked.append("mdoc asks: \(line(e))") }
        // The crash report and errors are notices, not dialogs.
        if optional(2) != "locked" && t.contains(where: { matches($0, "^(\\d+ notices?|Close notices|Dismiss notice|Send…)$") }) { asked.append("notice: \(line(e))") }
        if t.contains(where: { matches($0, "mdoc will ask for Keychain access|Preview of the macOS Keychain dialog") }) {
            asked.append("the Keychain explainer: \(line(e))")
        }
    }
    asked.forEach { print($0) }
    exit(asked.isEmpty ? 0 : 1)
case "qr":
    guard let image = NSImage(contentsOfFile: arg(1))?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { fail("no image", 2) }
    let request = VNDetectBarcodesRequest()
    request.symbologies = [.qr]
    try? VNImageRequestHandler(cgImage: image).perform([request])
    guard let text = request.results?.compactMap(\.payloadStringValue).first else { fail("no QR code") }
    // Vision prints driver notes to stdout on a hosted runner, unended.
    print("\n" + text)
case "ocr":
    guard let image = NSImage(contentsOfFile: arg(1))?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { fail("no image", 2) }
    let request = VNRecognizeTextRequest()
    request.usesLanguageCorrection = false
    try? VNImageRequestHandler(cgImage: image).perform([request])
    print("\n" + (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }.joined(separator: "\n"))
default: fail(usage, 2)
}
