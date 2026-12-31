// The macOS hands of smoke-native.py: accessibility reads, key
// posting and text selection, one command per run, one JSON line out.
// It reads and writes only what the journey names; it never searches other
// apps' windows. Build: swiftc -O scripts/macos-journey.swift -o helper
import AppKit
import ApplicationServices

func out(_ value: [String: Any]) {
    let data = try! JSONSerialization.data(withJSONObject: value, options: [.sortedKeys])
    FileHandle.standardOutput.write(data + Data("\n".utf8))
}

func fail(_ code: String) -> Never {
    out(["error": code])
    exit(1)
}

func attribute(_ element: AXUIElement, _ name: String) -> AnyObject? {
    var value: AnyObject?
    return AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success ? value : nil
}

func string(_ element: AXUIElement, _ name: String) -> String {
    attribute(element, name) as? String ?? ""
}

func label(_ element: AXUIElement) -> String {
    let description = string(element, kAXDescriptionAttribute)
    return description.isEmpty ? string(element, kAXTitleAttribute) : description
}

func elements(_ element: AXUIElement, _ name: String) -> [AXUIElement] {
    (attribute(element, name) as? [AnyObject] ?? []).map { $0 as! AXUIElement }
}

func pid(of element: AXUIElement) -> pid_t {
    var pid: pid_t = 0
    AXUIElementGetPid(element, &pid)
    return pid
}

func range(_ element: AXUIElement) -> [Int]? {
    guard let value = attribute(element, kAXSelectedTextRangeAttribute) else { return nil }
    var range = CFRange()
    guard AXValueGetValue(value as! AXValue, .cfRange, &range) else { return nil }
    return [range.location, range.length]
}

/// The text area of the window showing this document, found by role (TextEdit
/// has one per window). TextEdit can restore other documents at launch, so
/// only the journey's own window is read or selected.
func documentWindows(_ app: AXUIElement, _ path: String) -> [AXUIElement] {
    let wanted = URL(fileURLWithPath: path).resolvingSymlinksInPath().path
    return elements(app, kAXWindowsAttribute).filter {
        URL(string: string($0, kAXDocumentAttribute))?.resolvingSymlinksInPath().path == wanted
    }
}

func textArea(_ app: AXUIElement, _ path: String) -> AXUIElement? {
    var stack = documentWindows(app, path)
    var seen = 0
    while let item = stack.popLast(), seen < 2000 {
        seen += 1
        if string(item, kAXRoleAttribute) == kAXTextAreaRole { return item }
        stack.append(contentsOf: elements(item, kAXChildrenAttribute))
    }
    return nil
}

/// Every window title and visible string under these elements, bounded; used only on
/// Ibis's own windows, whose content is the journey's invented library.
func strings(_ windows: [AXUIElement]) -> [String: Any] {
    let titles = windows.map { string($0, kAXTitleAttribute) }
    var found: [String] = []
    var stack = Array(windows.reversed())
    var seen = 0
    while let item = stack.popLast(), seen < 4000 {
        seen += 1
        for name in [kAXValueAttribute, kAXTitleAttribute, kAXDescriptionAttribute] {
            let text = string(item, name)
            if !text.isEmpty { found.append(text) }
        }
        // Reversed, so strings come out in reading order and a title split by
        // match highlighting reads back joined.
        stack.append(contentsOf: elements(item, kAXChildrenAttribute).reversed())
    }
    return ["windows": titles, "strings": found, "complete": seen < 4000]
}

/// What VoiceOver can call a control: its own words, or those of the label beside it.
func names(_ element: AXUIElement) -> [String] {
    var names = [kAXDescriptionAttribute, kAXTitleAttribute, kAXPlaceholderValueAttribute].map { string(element, $0) }
    if let beside = attribute(element, kAXTitleUIElementAttribute) {
        let label = beside as! AXUIElement
        names += [string(label, kAXValueAttribute), string(label, kAXTitleAttribute)]
    }
    // A word inside another text comes wrapped in marks that keep its direction.
    return names.map { $0.filter { !("\u{2066}"..."\u{2069}").contains($0) } }
}

/// In reading order. Stop at the requested match instead of asking AppKit for
/// every control in a long import after the button has already been found.
func controls(_ roots: [AXUIElement], _ roles: Set<String>, _ name: String = "", through index: Int? = nil) -> [AXUIElement] {
    var stack = Array(roots.reversed())
    var found: [AXUIElement] = []
    var seen = 0
    while let item = stack.popLast(), seen < 4000 {
        seen += 1
        if roles.contains(string(item, kAXRoleAttribute)), name.isEmpty || names(item).contains(name) {
            found.append(item)
            if found.count - 1 == index { break }
        }
        stack.append(contentsOf: elements(item, kAXChildrenAttribute).reversed())
    }
    return found
}

func frame(_ element: AXUIElement) -> CGRect {
    var origin = CGPoint.zero, size = CGSize.zero
    if let value = attribute(element, kAXPositionAttribute) { AXValueGetValue(value as! AXValue, .cgPoint, &origin) }
    if let value = attribute(element, kAXSizeAttribute) { AXValueGetValue(value as! AXValue, .cgSize, &size) }
    return CGRect(origin: origin, size: size)
}

/// Ibis's own windows but the picker, and any menu open over them.
func pages(_ app: AXUIElement) -> [AXUIElement] {
    elements(app, kAXWindowsAttribute).filter { string($0, kAXTitleAttribute) != pickerTitle }
        + elements(app, kAXChildrenAttribute).filter { string($0, kAXRoleAttribute) == kAXMenuRole }
}

func press(_ element: AXUIElement) -> Bool {
    guard attribute(element, kAXEnabledAttribute) as? Bool != false else { return false }
    // An open menu holds its answer until it closes, so do not wait for it.
    AXUIElementSetMessagingTimeout(element, 1)
    let result = AXUIElementPerformAction(element, kAXPressAction as CFString)
    return result == .success || result == .cannotComplete
}

let pickerTitle = "Ibis, citation picker"
let menuButtons: Set<String> = [kAXMenuButtonRole, kAXPopUpButtonRole]
let keyCodes: [String: CGKeyCode] = ["a": 0, "s": 1, "f": 3, "g": 5, "z": 6, "x": 7, "v": 9, "q": 12, "w": 13, "y": 16,
                                     "return": 36, "k": 40, "delete": 51, "escape": 53, "down": 125]

func post(_ code: CGKeyCode, _ flags: CGEventFlags, unicode: [UniChar] = [], to target: pid_t? = nil) {
    let source = CGEventSource(stateID: .hidSystemState)
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: source, virtualKey: code, keyDown: down) else { fail("event") }
        event.flags = flags
        if !unicode.isEmpty { event.keyboardSetUnicodeString(stringLength: unicode.count, unicodeString: unicode) }
        if let target { event.postToPid(target) }
        else { event.post(tap: .cghidEventTap) }
        usleep(6_000)  // The HID tap drops a key posted right after another, on a busy Mac also after 2 ms.
    }
}

/// A person can take the Mac back at any moment, so every key first looks where it would go:
/// Ibis under test, or the TextEdit and Terminal windows this try opened. With IBIS_TRY_EDITOR only Ibis, or PROCESS:PATH
/// that document, because Ibis can hold the keyboard behind it. A window of any other Ibis ends the run: it looks the same.
func requireOurs() {
    guard let ibis = ProcessInfo.processInfo.environment["IBIS_TRY_PID"].flatMap(Int32.init) else { return }
    // The system names the focus only to a process that has spoken to the window server.
    let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    // A system prompt takes the keyboard while the app behind it still counts as the one in front.
    let prompts: Set = ["CoreServicesUIAgent", "SecurityAgent", "UserNotificationCenter", "universalAccessAuthWarn"]
    if windows.contains(where: { prompts.contains($0[kCGWindowOwnerName as String] as? String ?? "") }) { fail("system-prompt") }
    let shown = Set(windows.filter { $0[kCGWindowLayer as String] as? Int != 25 && $0[kCGWindowAlpha as String] as? Double ?? 0 > 0 }
        .compactMap { $0[kCGWindowOwnerPID as String] as? Int32 })
    if NSWorkspace.shared.runningApplications.contains(where: {
        $0.bundleIdentifier?.hasPrefix("com.ibiscite.ibis") == true && $0.processIdentifier != ibis && shown.contains($0.processIdentifier)
    }) { fail("another-ibis") }
    let named = ProcessInfo.processInfo.environment["IBIS_TRY_EDITOR"]
    let editor = named?.split(separator: ":", maxSplits: 1).map(String.init) ?? []
    for _ in 0..<25 {
        let front = NSWorkspace.shared.frontmostApplication
        let focus = attribute(AXUIElementCreateSystemWide(), kAXFocusedUIElementAttribute).map { pid(of: $0 as! AXUIElement) }
        if editor.isEmpty && (front?.processIdentifier == ibis || focus == ibis) { return }
        if named == nil, let front, focus == nil || focus == front.processIdentifier {
            if front.bundleIdentifier == "com.apple.Terminal" { return }
            if front.bundleIdentifier == "com.apple.TextEdit",
               let path = ProcessInfo.processInfo.environment["IBIS_TRY_DOCUMENT"],
               let focused = attribute(AXUIElementCreateApplication(front.processIdentifier), kAXFocusedWindowAttribute),
               documentWindows(AXUIElementCreateApplication(front.processIdentifier), path).contains(where: { CFEqual($0, focused) }) {
                return
            }
        }
        if editor.count == 2, let front, String(front.processIdentifier) == editor[0], focus == nil || focus == front.processIdentifier,
           let window = attribute(AXUIElementCreateApplication(front.processIdentifier), kAXFocusedWindowAttribute),
           let file = URL(string: string(window as! AXUIElement, kAXDocumentAttribute)),
           file.resolvingSymlinksInPath().path == URL(fileURLWithPath: editor[1]).resolvingSymlinksInPath().path { return }
        usleep(20_000)
    }
    fail("another-app-in-front")
}

let arguments = Array(CommandLine.arguments.dropFirst())
guard let command = arguments.first else { fail("usage") }
let system = AXUIElementCreateSystemWide()
switch command {
case "trusted":
    out(["accessibility": AXIsProcessTrusted(), "post_event": CGPreflightPostEventAccess()])
case "front":
    let app = NSWorkspace.shared.frontmostApplication
    out(["pid": Int(app?.processIdentifier ?? 0), "bundle": app?.bundleIdentifier ?? ""])
case "focus":
    // Where typed keys go now: the system-wide focused element and its owner.
    _ = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID)  // Without it the system names no focus here.
    guard let focused = attribute(system, kAXFocusedUIElementAttribute) else { out(["pid": 0]); break }
    let element = focused as! AXUIElement
    out(["pid": Int(pid(of: element)), "role": string(element, kAXRoleAttribute),
         "label": string(element, kAXDescriptionAttribute), "value": string(element, kAXValueAttribute)])
case "picker":
    // A non-activating panel takes the keyboard without making Ibis the active
    // app, so the system-wide focus can stay with the app behind it. Report
    // Ibis's own focused element and which of its windows are on screen.
    guard arguments.count == 2, let target = pid_t(arguments[1]) else { fail("usage") }
    let listed = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]] ?? []
    let own = listed.filter { ($0[kCGWindowOwnerPID as String] as? Int) == Int(target) }
    let onscreen = own.map { $0[kCGWindowName as String] as? String ?? "" }
    // The front one with a title, for a picture of it alone.
    let front = own.first { ($0[kCGWindowName as String] as? String)?.isEmpty == false }
    let app = AXUIElementCreateApplication(target)
    let focused = attribute(app, kAXFocusedUIElementAttribute).map { $0 as! AXUIElement }
    let systemFocus = attribute(system, kAXFocusedUIElementAttribute).map { pid(of: $0 as! AXUIElement) } ?? 0
    let role = focused.map { string($0, kAXRoleAttribute) } ?? ""
    let name = focused.map(label) ?? ""
    let value = focused.map { string($0, kAXValueAttribute) } ?? ""
    out(["onscreen": onscreen, "window": front?[kCGWindowNumber as String] as? Int ?? 0, "role": role, "label": name, "value": value, "system_pid": Int(systemFocus)])
case "strings":
    // strings PID [WINDOW-TITLE]
    guard arguments.count == 2 || arguments.count == 3, let target = pid_t(arguments[1]) else { fail("usage") }
    let app = AXUIElementCreateApplication(target)
    out(strings(elements(app, kAXWindowsAttribute).filter {
        arguments.count == 2 || string($0, kAXTitleAttribute) == arguments[2]
    }))
case "control":
    // control PID ROLE,ROLE NAME NTH [press|focus]
    guard arguments.count == 5 || arguments.count == 6, let target = pid_t(arguments[1]), let nth = Int(arguments[4])
    else { fail("usage") }
    let roles = Set(arguments[2].split(separator: ",").map(String.init))
    let found = controls(pages(AXUIElementCreateApplication(target)), roles, arguments[3], through: nth)
    guard found.indices.contains(nth) else { out(["found": false]); break }
    var done = true
    switch arguments.dropFirst(5).first {
    case "press"?: done = press(found[nth])
    case "focus"?:
        done = AXUIElementSetAttributeValue(found[nth], kAXFocusedAttribute as CFString, kCFBooleanTrue) == .success
    case nil: break
    default: fail("usage")
    }
    let value = attribute(found[nth], kAXValueAttribute)
    out(["found": true, "done": done, "enabled": attribute(found[nth], kAXEnabledAttribute) as? Bool ?? true, "focused": attribute(found[nth], kAXFocusedAttribute) as? Bool ?? false,
         "value": value as? String ?? (value as? NSNumber)?.stringValue ?? ""])
case "file-dialog":
    // file-dialog PID [press]: the system's file dialog, known by its own identifiers, and its default button.
    guard arguments.count == 2 || arguments.count == 3, let target = pid_t(arguments[1]) else { fail("usage") }
    let app = AXUIElementCreateApplication(target)
    let windows = elements(app, kAXWindowsAttribute)
    let dialogs = (windows + controls(windows, [kAXSheetRole])).filter { string($0, kAXIdentifierAttribute) == "open-panel" }
    let button = controls(dialogs, [kAXButtonRole]).first { string($0, kAXIdentifierAttribute) == "OKButton" }
    out(["found": !dialogs.isEmpty, "done": arguments.count == 3 && button.map(press) == true])
case "picker-press":
    // picker-press PID NAME: press that button in the picker.
    guard arguments.count == 3, let target = pid_t(arguments[1]) else { fail("usage") }
    let picker = elements(AXUIElementCreateApplication(target), kAXWindowsAttribute).filter {
        string($0, kAXTitleAttribute) == pickerTitle
    }
    out(["done": controls(picker, [kAXButtonRole], arguments[2], through: 0).first.map(press) ?? false])
case "raise":
    // raise PID: bring Ibis's own window forward, not the picker.
    guard arguments.count == 2, let target = pid_t(arguments[1]), let app = NSRunningApplication(processIdentifier: target),
          let page = pages(AXUIElementCreateApplication(target)).first else { fail("usage") }
    let raised = AXUIElementPerformAction(page, kAXRaiseAction as CFString) == .success
    out(["done": app.activate() && raised])
case "menu":
    // menu PID BUTTON ENTRY...: an entry with a menu of its own opens it for the next one.
    guard arguments.count >= 4, let target = pid_t(arguments[1]) else { fail("usage") }
    let app = AXUIElementCreateApplication(target)
    guard let button = controls(pages(app), menuButtons, arguments[2], through: 0).first, press(button) else {
        out(["done": false])
        break
    }
    var opened: AXUIElement?
    for entry in arguments.dropFirst(3) {
        var item: AXUIElement?
        for _ in 0..<40 where item == nil {
            usleep(100_000)
            item = controls(opened.map { [$0] } ?? [button] + pages(app), [kAXMenuItemRole], entry, through: 0).first
        }
        guard let item, press(item) else {
            let offered = controls(opened.map { [$0] } ?? [button], [kAXMenuItemRole]).map(label).filter { !$0.isEmpty }
            if offered.isEmpty {  // The window was still drawing: close the menu, and the caller tries again.
                for menu in controls([button], [kAXMenuRole]) { AXUIElementPerformAction(menu, kAXCancelAction as CFString) }
                out(["done": false])
                exit(0)
            }
            fail("no menu item \(entry) among \(offered.joined(separator: ", "))")
        }
        opened = item
    }
    out(["done": true])
case "rows":
    guard arguments.count == 2, let target = pid_t(arguments[1]) else { fail("usage") }
    // A list that slid out of its window still names its rows, and nobody can see them.
    let lists = pages(AXUIElementCreateApplication(target)).flatMap { page in
        controls([page], [kAXScrollAreaRole]).filter { frame(page).insetBy(dx: -1, dy: -1).contains(frame($0)) }
    }
    out(["rows": controls(lists, [kAXRowRole]).map { strings([$0])["strings"] as Any }])
case "chosen":
    // chosen PID: how many rows are selected in the lists after the first, which is the sidebar's.
    guard arguments.count == 2, let target = pid_t(arguments[1]) else { fail("usage") }
    out(["counts": controls(pages(AXUIElementCreateApplication(target)), [kAXOutlineRole, kAXTableRole]).dropFirst()
        .map { elements($0, kAXSelectedRowsAttribute).count }])
case "select-rows":
    // select-rows PID TITLE...: select only the list rows that show these titles.
    guard arguments.count >= 3, let target = pid_t(arguments[1]) else { fail("usage") }
    let titles = arguments.dropFirst(2)
    let rows = controls(pages(AXUIElementCreateApplication(target)), [kAXRowRole]).filter {
        !Set(strings([$0])["strings"] as? [String] ?? []).isDisjoint(with: titles)
    }
    guard rows.count == titles.count, let parent = attribute(rows[0], kAXParentAttribute) else { out(["done": false]); break }
    out(["done": AXUIElementSetAttributeValue(parent as! AXUIElement, kAXSelectedRowsAttribute as CFString,
                                              rows as CFArray) == .success])
case "document":
    // document PID PATH
    guard arguments.count == 3, let target = pid_t(arguments[1]) else { fail("usage") }
    guard let area = textArea(AXUIElementCreateApplication(target), arguments[2]) else { out(["available": false]); break }
    out(["available": true, "text": string(area, kAXValueAttribute), "selection": range(area) as Any])
case "click":
    // click PID PATH: in that document's window, as a person does before writing. An app opened by a script can be
    // in front without having the keyboard, and then no app can tell where a paste would go.
    guard arguments.count == 3, let target = pid_t(arguments[1]) else { fail("usage") }
    let app = AXUIElementCreateApplication(target)
    guard NSWorkspace.shared.frontmostApplication?.processIdentifier == target, let area = textArea(app, arguments[2]),
          let window = attribute(area, kAXWindowAttribute).map({ $0 as! AXUIElement }),
          let position = attribute(window, kAXPositionAttribute), let extent = attribute(window, kAXSizeAttribute)
    else { out(["done": false]); break }
    var origin = CGPoint.zero, size = CGSize.zero
    AXValueGetValue(position as! AXValue, .cgPoint, &origin)
    AXValueGetValue(extent as! AXValue, .cgSize, &size)
    let point = CGPoint(x: origin.x + size.width / 2, y: origin.y + size.height / 2)
    var hit: AXUIElement?
    guard AXUIElementCopyElementAtPosition(system, Float(point.x), Float(point.y), &hit) == .success,
          let hit, pid(of: hit) == target else { out(["done": false]); break }
    for type in [CGEventType.leftMouseDown, .leftMouseUp] {
        CGEvent(mouseEventSource: CGEventSource(stateID: .hidSystemState), mouseType: type, mouseCursorPosition: point,
                mouseButton: .left)?.post(tap: .cghidEventTap)
        usleep(20_000)
    }
    out(["done": true])
case "select":
    // select PID PATH START LENGTH
    guard arguments.count == 5, let target = pid_t(arguments[1]), let start = Int(arguments[3]),
          let length = Int(arguments[4]) else { fail("usage") }
    guard let area = textArea(AXUIElementCreateApplication(target), arguments[2]) else { fail("no-text-area") }
    var wanted = CFRange(location: start, length: length)
    guard let value = AXValueCreate(.cfRange, &wanted),
          AXUIElementSetAttributeValue(area, kAXSelectedTextRangeAttribute as CFString, value) == .success
    else { fail("select") }
    out(["selection": range(area) as Any])
case "key":
    // key NAME [cmd] [shift] [ctrl] [alt]
    guard arguments.count >= 2, let code = keyCodes[arguments[1]] else { fail("usage") }
    var flags: CGEventFlags = []
    for modifier in arguments.dropFirst(2) {
        switch modifier {
        case "cmd": flags.insert(.maskCommand)
        case "shift": flags.insert(.maskShift)
        case "ctrl": flags.insert(.maskControl)
        case "alt": flags.insert(.maskAlternate)
        default: fail("usage")
        }
    }
    requireOurs()
    post(code, flags)
    out(["posted": true])
case "type":
    guard arguments.count == 2 else { fail("usage") }
    for character in arguments[1] {
        requireOurs()
        post(0, [], unicode: Array(String(character).utf16))
    }
    out(["posted": true])
case "picker-search":
    guard arguments.count == 3 || arguments.count == 4, let target = pid_t(arguments[1]),
          let app = NSRunningApplication(processIdentifier: target),
          app.bundleIdentifier == "com.ibiscite.ibis.native",
          app.bundleURL?.resolvingSymlinksInPath().path == URL(fileURLWithPath: arguments[2]).resolvingSymlinksInPath().path
    else { out(["found": false]); break }
    let windows = elements(AXUIElementCreateApplication(target), kAXWindowsAttribute)
        .filter { string($0, kAXTitleAttribute) == pickerTitle }
    guard windows.count == 1 else { out(["found": false]); break }
    var stack = windows
    var fields: [AXUIElement] = []
    var seen = 0
    while let item = stack.popLast(), seen < 4000 {
        seen += 1
        if string(item, kAXRoleAttribute) == kAXTextFieldRole, label(item) == "Search references", pid(of: item) == target {
            fields.append(item)
        }
        stack.append(contentsOf: elements(item, kAXChildrenAttribute))
    }
    guard stack.isEmpty, fields.count == 1, let field = fields.first else { out(["found": false]); break }
    var changed = false
    if arguments.count == 4 {
        var writable = DarwinBoolean(false)
        changed = AXUIElementIsAttributeSettable(field, kAXValueAttribute as CFString, &writable) == .success &&
            writable.boolValue && AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, arguments[3] as CFString) == .success
    }
    out(["found": true, "changed": changed, "value": string(field, kAXValueAttribute)])
case "collector-key":
    guard arguments.count == 3, let target = pid_t(arguments[1]),
          arguments[2].hasPrefix("ibis-journey-collector-") else { fail("usage") }
    let front = NSWorkspace.shared.frontmostApplication
    let app = AXUIElementCreateApplication(target)
    // Terminal can have app-level AX focus when the system-wide attribute is absent.
    guard front?.processIdentifier == target, front?.bundleIdentifier == "com.apple.Terminal",
          let focused = attribute(system, kAXFocusedUIElementAttribute)
              ?? attribute(app, kAXFocusedUIElementAttribute),
          pid(of: focused as! AXUIElement) == target,
          let window = attribute(app, kAXFocusedWindowAttribute),
          string(window as! AXUIElement, kAXTitleAttribute).contains(arguments[2]) else {
        out(["posted": false])
        break
    }
    post(0, [], unicode: Array("z".utf16), to: target)
    out(["posted": true])
case "close", "close-document":
    guard arguments.count == 3, let target = pid_t(arguments[1]) else { fail("usage") }
    let app = AXUIElementCreateApplication(target)
    let windows: [AXUIElement]
    if arguments[0] == "close-document" {
        windows = documentWindows(app, arguments[2])
    } else {
        guard arguments[2].hasPrefix("ibis-journey-collector-") else { fail("usage") }
        windows = elements(app, kAXWindowsAttribute).filter { string($0, kAXTitleAttribute).contains(arguments[2]) }
    }
    var closed = 0
    for window in windows {
        if let button = attribute(window, kAXCloseButtonAttribute),
           AXUIElementPerformAction(button as! AXUIElement, kAXPressAction as CFString) == .success { closed += 1 }
    }
    if command == "close-document", closed == 1, let instance = NSRunningApplication(processIdentifier: target),
       instance.bundleIdentifier == "com.apple.TextEdit" {
        // Only the isolated instance opened for this document, and only if empty.
        for _ in 0..<10 {
            if let windows = attribute(app, kAXWindowsAttribute) as? [AnyObject], windows.isEmpty {
                instance.terminate()
                break
            }
            usleep(50_000)
        }
    }
    out(["closed": closed])
default:
    fail("usage")
}
