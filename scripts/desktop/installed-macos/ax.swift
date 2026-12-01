// Drives one macOS app from outside, for the installed-app checks on a hosted
// runner (#1456, #1457): the Accessibility tree, presses, windows, drags.
// Build: swiftc -O ax.swift -o ax. Usage is in `usage` below.
// GPUI builds its tree only after a client asks: the first ask is made by
// `tree` and `wait`, which then look again (about 4 s).
import AppKit
import ApplicationServices
import Vision

let usage = """
ax trusted                         can this process use Accessibility, post events
ax tree PID [SECONDS]              every element, once the window has content
ax extras PID                      the app's menu bar item and its tree
ax wait PID TEXT SECONDS           until an element's text contains TEXT
ax press PID TEXT [ROLE] [NTH]     AXPress the NTH (0) element named TEXT
ax pressextra PID                  AXPress the app's menu bar item
ax menu PID ITEM...                press a menu bar path, e.g. mdoc "About mdoc"
ax at PID TEXT [ROLE]              the element's centre as "x y"
ax click X Y                       a real mouse click
ax drag X1 Y1 X2 Y2                a real mouse drag
ax type TEXT                       real key events
ax key CODE [cmd,shift,ctrl]       a real key press
ax windows [OWNER]                 on-screen windows: id, owner, layer, bounds
ax ocr FILE.png                    the text drawn in a window capture
ax dialogs                         windows of the system's prompt processes
"""

func fail(_ s: String) -> Never { FileHandle.standardError.write((s + "\n").data(using: .utf8)!); exit(1) }
func copy(_ e: AXUIElement, _ a: String) -> CFTypeRef? {
    var v: CFTypeRef?
    return AXUIElementCopyAttributeValue(e, a as CFString, &v) == .success ? v : nil
}
func str(_ e: AXUIElement, _ a: String) -> String {
    guard let v = copy(e, a) else { return "" }
    if let s = v as? String { return s }
    if let n = v as? NSNumber { return n.stringValue }
    return ""
}
func children(_ e: AXUIElement) -> [AXUIElement] { (copy(e, kAXChildrenAttribute) as? [AXUIElement]) ?? [] }
func frame(_ e: AXUIElement) -> CGRect? {
    var p = CGPoint.zero, s = CGSize.zero
    guard let pv = copy(e, kAXPositionAttribute), let sv = copy(e, kAXSizeAttribute) else { return nil }
    AXValueGetValue(pv as! AXValue, .cgPoint, &p)
    AXValueGetValue(sv as! AXValue, .cgSize, &s)
    return CGRect(origin: p, size: s)
}
func texts(_ e: AXUIElement) -> [String] {
    [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute, kAXHelpAttribute, kAXIdentifierAttribute]
        .map { str(e, $0) }.filter { !$0.isEmpty }
}
func actions(_ e: AXUIElement) -> [String] {
    var n: CFArray?
    return AXUIElementCopyActionNames(e, &n) == .success ? (n as? [String]) ?? [] : []
}
func walk(_ e: AXUIElement, _ depth: Int, _ visit: (AXUIElement, Int) -> Bool) {
    if depth > 40 || !visit(e, depth) { return }
    for c in children(e) { walk(c, depth + 1, visit) }
}
func line(_ e: AXUIElement, _ depth: Int) -> String {
    let f = frame(e).map { " [\(Int($0.minX)),\(Int($0.minY)) \(Int($0.width))x\(Int($0.height))]" } ?? ""
    let t = texts(e).map { "\"" + $0.prefix(160).replacingOccurrences(of: "\n", with: "⏎") + "\"" }.joined(separator: " ")
    let a = actions(e).map { $0.replacingOccurrences(of: "AX", with: "") }.joined(separator: ",")
    return String(repeating: "  ", count: depth) + str(e, kAXRoleAttribute) + " " + t + f + (a.isEmpty ? "" : " <\(a)>")
}
func app(_ pid: String) -> AXUIElement {
    guard let p = Int32(pid) else { fail("bad pid \(pid)") }
    let a = AXUIElementCreateApplication(p)
    AXUIElementSetMessagingTimeout(a, 10)
    // Unsupported (-25205) but still what wakes GPUI's tree.
    AXUIElementSetAttributeValue(a, "AXManualAccessibility" as CFString, kCFBooleanTrue)
    return a
}
func roots(_ a: AXUIElement) -> [AXUIElement] {
    (copy(a, kAXWindowsAttribute) as? [AXUIElement]) ?? []
}
func find(_ a: AXUIElement, _ text: String, _ role: String?, _ nth: Int = 0, exact: Bool = true) -> AXUIElement? {
    var hits: [AXUIElement] = []
    // The shelf's popup is not always among AXWindows, so the app's own
    // children are walked too, without the menu bar.
    for r in roots(a) + children(a).filter({ str($0, kAXRoleAttribute) != kAXMenuBarRole }) {
        walk(r, 0) { e, _ in
            let t = texts(e)
            if (role == nil || str(e, kAXRoleAttribute) == role)
                && t.contains(where: { exact ? $0 == text : $0.localizedCaseInsensitiveContains(text) })
                && !hits.contains(where: { CFEqual($0, e) }) { hits.append(e) }
            return true
        }
    }
    return nth < hits.count ? hits[nth] : nil
}
func post(_ t: CGEventType, _ p: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: t, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
}
func num(_ s: String) -> CGFloat { CGFloat(Double(s) ?? 0) }
func windowList(_ keep: (String) -> Bool) {
    let l = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    for w in l {
        let owner = w[kCGWindowOwnerName as String] as? String ?? ""
        guard keep(owner) else { continue }
        let b = w[kCGWindowBounds as String] as? [String: CGFloat] ?? [:]
        let name = w[kCGWindowName as String] as? String ?? ""
        print("\(w[kCGWindowNumber as String] ?? 0)\t\(owner)\t\(w[kCGWindowLayer as String] ?? 0)\t\(Int(b["X"] ?? 0)),\(Int(b["Y"] ?? 0)) \(Int(b["Width"] ?? 0))x\(Int(b["Height"] ?? 0))\t\(w[kCGWindowOwnerPID as String] ?? 0)\t\(name)")
    }
}

let args = Array(CommandLine.arguments.dropFirst())
guard let cmd = args.first else { fail(usage) }
func arg(_ i: Int) -> String {
    guard i < args.count else { fail(usage) }
    return args[i]
}

switch cmd {
case "trusted":
    print("accessibility=\(AXIsProcessTrusted()) postEvents=\(CGPreflightPostEventAccess()) screenCapture=\(CGPreflightScreenCaptureAccess())")
    exit(AXIsProcessTrusted() ? 0 : 1)
case "tree":
    let a = app(arg(1)), end = Date().addingTimeInterval(Double(args.count > 2 ? args[2] : "10")!)
    var out: [String] = []
    repeat {
        out = []
        for r in roots(a) { walk(r, 0) { e, d in out.append(line(e, d)); return true } }
        if out.count > 8 { break }
        Thread.sleep(forTimeInterval: 0.5)
    } while Date() < end
    print(out.joined(separator: "\n"))
    exit(out.count > 8 ? 0 : 1)
case "extras":
    guard let bar = copy(app(arg(1)), "AXExtrasMenuBar") else { fail("no AXExtrasMenuBar") }
    walk(bar as! AXUIElement, 0) { e, d in print(line(e, d)); return true }
case "pressextra":
    guard let bar = copy(app(arg(1)), "AXExtrasMenuBar"), let item = children(bar as! AXUIElement).first else { fail("no menu bar item") }
    let r = AXUIElementPerformAction(item, kAXPressAction as CFString)
    print("press \(r.rawValue)")
    exit(r == .success ? 0 : 1)
case "wait":
    let a = app(arg(1)), end = Date().addingTimeInterval(Double(arg(3)) ?? 10)
    repeat {
        if let e = find(a, arg(2), nil, exact: false) { print(line(e, 0)); exit(0) }
        Thread.sleep(forTimeInterval: 0.5)
    } while Date() < end
    fail("not found: \(arg(2))")
case "press":
    let a = app(arg(1)), role = args.count > 3 && !args[3].isEmpty ? args[3] : nil
    let nth = args.count > 4 ? Int(args[4])! : 0
    guard let e = find(a, arg(2), role, nth) ?? find(a, arg(2), role, nth, exact: false) else { fail("not found: \(arg(2))") }
    let r = AXUIElementPerformAction(e, kAXPressAction as CFString)
    print("press \(r.rawValue): \(line(e, 0))")
    exit(r == .success ? 0 : 1)
case "menu":
    guard let bar = copy(app(arg(1)), kAXMenuBarAttribute) else { fail("no menu bar") }
    var at = bar as! AXUIElement
    for name in args.dropFirst(2) {
        // Direct items only: the Apple menu's Recent Items names apps too.
        let below = children(at).flatMap { str($0, kAXRoleAttribute) == kAXMenuRole ? children($0) : [$0] }
        let next = below.first { str($0, kAXTitleAttribute) == name }
        guard let n = next else { fail("no menu item \(name)") }
        at = n
    }
    let r = AXUIElementPerformAction(at, kAXPressAction as CFString)
    print("menu \(r.rawValue)")
    exit(r == .success ? 0 : 1)
case "at":
    let a = app(arg(1)), role = args.count > 3 ? args[3] : nil
    guard let e = find(a, arg(2), role) ?? find(a, arg(2), role, exact: false), let f = frame(e) else { fail("not found: \(arg(2))") }
    print("\(Int(f.midX)) \(Int(f.midY))")
case "click":
    let p = CGPoint(x: num(arg(1)), y: num(arg(2)))
    post(.mouseMoved, p); Thread.sleep(forTimeInterval: 0.2)
    post(.leftMouseDown, p); Thread.sleep(forTimeInterval: 0.1); post(.leftMouseUp, p)
case "drag":
    let s = CGPoint(x: num(arg(1)), y: num(arg(2))), d = CGPoint(x: num(arg(3)), y: num(arg(4)))
    post(.mouseMoved, s); Thread.sleep(forTimeInterval: 0.5)
    post(.leftMouseDown, s); Thread.sleep(forTimeInterval: 0.6)
    for i in 1...40 {
        let t = CGFloat(i) / 40
        post(.leftMouseDragged, CGPoint(x: s.x + (d.x - s.x) * t, y: s.y + (d.y - s.y) * t))
        Thread.sleep(forTimeInterval: 0.04)
    }
    for _ in 1...5 { post(.leftMouseDragged, d); Thread.sleep(forTimeInterval: 0.2) }
    post(.leftMouseUp, d)
    Thread.sleep(forTimeInterval: 0.5)
case "type":
    for ch in arg(1) {
        for down in [true, false] {
            let e = CGEvent(keyboardEventSource: nil, virtualKey: 0, keyDown: down)
            let u = Array(String(ch).utf16)
            e?.keyboardSetUnicodeString(stringLength: u.count, unicodeString: u)
            e?.post(tap: .cghidEventTap)
            Thread.sleep(forTimeInterval: 0.03)
        }
    }
case "key":
    var flags: CGEventFlags = []
    for f in (args.count > 2 ? args[2] : "").split(separator: ",") {
        if f == "cmd" { flags.insert(.maskCommand) }
        if f == "shift" { flags.insert(.maskShift) }
        if f == "ctrl" { flags.insert(.maskControl) }
    }
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: nil, virtualKey: CGKeyCode(Int(arg(1))!), keyDown: down)
        e?.flags = flags
        e?.post(tap: .cghidEventTap)
        Thread.sleep(forTimeInterval: 0.05)
    }
case "windows":
    let o = args.count > 1 ? args[1] : ""
    windowList { o.isEmpty || $0 == o }
case "ocr":
    guard let image = NSImage(contentsOfFile: arg(1))?.cgImage(forProposedRect: nil, context: nil, hints: nil) else { fail("no image") }
    let request = VNRecognizeTextRequest()
    request.usesLanguageCorrection = false
    try? VNImageRequestHandler(cgImage: image).perform([request])
    let lines = (request.results ?? []).compactMap { $0.topCandidates(1).first?.string }
    print(lines.joined(separator: "\n"))
    exit(lines.isEmpty ? 1 : 0)
case "dialogs":
    let prompts = ["CoreServicesUIAgent", "SecurityAgent", "coreautha", "UserNotificationCenter", "tccd", "universalAccessAuthWarn"]
    windowList { prompts.contains($0) }
default: fail(usage)
}
