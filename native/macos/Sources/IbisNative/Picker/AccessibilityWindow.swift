import AppKit
import ApplicationServices
import CryptoKit

enum AccessibilityWindow {
    /// The first question an app asks Accessibility takes about 40 ms, which is most of the time the picker has
    /// to learn what is selected. Asked at launch, it never makes the first shortcut copy instead of paste.
    static func warmUp() {
        guard AXIsProcessTrusted() else { return }
        DispatchQueue.global(qos: .utility).async {
            var ignored: CFTypeRef?
            AXUIElementCopyAttributeValue(AXUIElementCreateSystemWide(), kAXFocusedApplicationAttribute as CFString, &ignored)
        }
    }

    /// Word makes a document's text readable only once something asks for the parts around it, and takes two
    /// seconds for it. Asked when Word comes to the front, it can say where the caret is when the picker opens.
    static func readyText(of app: NSRunningApplication) {
        guard isWord(app), AXIsProcessTrusted() else { return }
        let word = AXUIElementCreateApplication(app.processIdentifier)
        DispatchQueue.global(qos: .utility).async {
            AXUIElementSetMessagingTimeout(word, wordPatience)
            var value: CFTypeRef?
            guard AXUIElementCopyAttributeValue(word, kAXFocusedUIElementAttribute as CFString, &value) == .success else { return }
            // Window, its pane, the scroll area, the pages.
            for _ in 0..<4 {
                guard let part = value, CFGetTypeID(part) == AXUIElementGetTypeID() else { return }
                var parts: CFTypeRef?
                guard AXUIElementCopyAttributeValue(part as! AXUIElement, kAXChildrenAttribute as CFString, &parts) == .success else { return }
                value = (parts as? [AXUIElement])?.first
            }
        }
    }

    private static func isWord(_ app: NSRunningApplication) -> Bool { app.bundleIdentifier?.lowercased() == "com.microsoft.word" }

    /// How long an app may take to answer one question, in seconds.
    private static let patience: Float = 0.06
    /// Word answers late while it works on a long document or after a citation.
    /// Its silence must not read as "another window", which loses the citation.
    private static let wordPatience: Float = 0.5

    private static func focusedWindow(of app: NSRunningApplication, patience: Float = patience) -> AXUIElement? {
        guard AXIsProcessTrusted() else { return nil }
        let element = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(element, patience)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXFocusedWindowAttribute as CFString, &value) == .success,
              let value, CFGetTypeID(value) == AXUIElementGetTypeID() else { return nil }
        return (value as! AXUIElement)
    }

    /// Read only the selection in the focused Zotero table. The engine checks
    /// the titles against the library and prefers Zotero's own selection.
    static func zoteroRows(_ app: NSRunningApplication) -> [String] {
        guard AXIsProcessTrusted() else { return [] }
        let root = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(root, patience)
        func get(_ node: AXUIElement, _ key: String) -> CFTypeRef? {
            var value: CFTypeRef?
            return AXUIElementCopyAttributeValue(node, key as CFString, &value) == .success ? value : nil
        }
        var current = get(root, kAXFocusedUIElementAttribute)
        for _ in 0..<6 {
            guard let node = current, CFGetTypeID(node) == AXUIElementGetTypeID() else { break }
            let table = node as! AXUIElement
            if let rows = get(table, kAXSelectedRowsAttribute) as? [AXUIElement], !rows.isEmpty {
                guard rows.count <= 50 else { return [] }
                let titles: [String] = rows.compactMap { row in
                    let cells = get(row, kAXChildrenAttribute) as? [AXUIElement] ?? []
                    for cell in cells.prefix(12) {
                        let id = get(cell, kAXIdentifierAttribute) as? String ?? ""
                        if id.contains("title") || cells.count == 1 {
                            return get(cell, kAXValueAttribute) as? String ?? get(cell, kAXTitleAttribute) as? String
                        }
                    }
                    return get(row, kAXTitleAttribute) as? String
                }
                guard titles.count == rows.count, titles.allSatisfy({ !$0.isEmpty && $0.utf8.count <= 2048 }) else { return [] }
                return titles
            }
            current = get(table, kAXParentAttribute)
        }
        return []
    }

    @MainActor struct WordDestination {
        struct Binding: Sendable {
            let path: String?
            let title: String?
            var reader: WordReader?
        }

        private let app: NSRunningApplication
        private let window: AXUIElement
        private let binding: Binding

        init?(_ app: NSRunningApplication) {
            guard AccessibilityWindow.isWord(app), let window = AccessibilityWindow.focusedWindow(of: app, patience: wordPatience) else { return nil }
            let path = AccessibilityWindow.documentURL(window, patience: wordPatience)?.path
            let title = AccessibilityWindow.title(window, patience: wordPatience).flatMap { $0.isEmpty ? nil : $0 }
            guard path != nil || title?.isEmpty == false else { return nil }
            self.app = app
            self.window = window
            self.binding = Binding(path: path, title: title, reader: WordReader())
        }

        func readAhead(_ binary: URL, _ configuration: URL?) {
            binding.reader?.start(binary, configuration, Binding(path: binding.path, title: binding.title), word: app.processIdentifier)
        }

        func offer() async -> PickerDocument {
            await binding.reader?.offer() ?? .unavailable
        }

        func baseline() { binding.reader?.baseline() }

        func stopReading() { binding.reader?.stop() }

        var savedPath: String? { binding.path }

        enum Answer: Sendable {
            case inFront(Binding)
            /// Another app, window or document is in front.
            case elsewhere
            /// Word is in front and too busy to say which document it shows.
            case silent
        }

        var active: Binding? { if case let .inFront(binding) = answer { binding } else { nil } }

        var answer: Answer {
            guard NSWorkspace.shared.frontmostApplication?.processIdentifier == app.processIdentifier else { return .elsewhere }
            let element = AXUIElementCreateApplication(app.processIdentifier)
            let (focused, late) = AccessibilityWindow.ask(element, kAXFocusedWindowAttribute)
            if late { return .silent }
            guard let focused, CFEqual(focused, window) else { return .elsewhere }
            if let path = binding.path {
                let (value, late) = AccessibilityWindow.ask(window, kAXDocumentAttribute)
                if late { return .silent }
                guard AccessibilityWindow.fileURL(value)?.path == path else { return .elsewhere }
            }
            if let title = binding.title {
                let (value, late) = AccessibilityWindow.ask(window, kAXTitleAttribute)
                if late { return .silent }
                guard value as? String == title else { return .elsewhere }
            }
            return .inFront(binding)
        }
    }

    /// What Word says about itself, and whether it was too busy to answer.
    private static func ask(_ element: AXUIElement, _ attribute: String) -> (value: CFTypeRef?, late: Bool) {
        AXUIElementSetMessagingTimeout(element, wordPatience)
        var value: CFTypeRef?
        let result = AXUIElementCopyAttributeValue(element, attribute as CFString, &value)
        return (result == .success ? value : nil, result == .cannotComplete)
    }

    static func documentURL(_ app: NSRunningApplication) -> URL? {
        reportedDocument(app)?.standardizedFileURL
    }

    /// Preserve the URL as reported for the engine's exact local path check.
    static func reportedDocument(_ app: NSRunningApplication) -> URL? {
        focusedWindow(of: app).flatMap { documentURL($0, standardize: false) }
    }

    private static func documentURL(_ window: AXUIElement, patience: Float = patience, standardize: Bool = true) -> URL? {
        AXUIElementSetMessagingTimeout(window, patience)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(window, kAXDocumentAttribute as CFString, &value) == .success else { return nil }
        return fileURL(value, standardize: standardize)
    }

    private static func fileURL(_ value: CFTypeRef?, standardize: Bool = true) -> URL? {
        guard let path = value as? String, let url = URL(string: path),
              url.isFileURL, !url.lastPathComponent.isEmpty else { return nil }
        return standardize ? url.standardizedFileURL : url
    }

    /// The focused window's title, for apps that do not report a document.
    static func title(_ app: NSRunningApplication) -> String? {
        focusedWindow(of: app).flatMap { title($0) }
    }

    private static func title(_ window: AXUIElement, patience: Float = patience) -> String? {
        AXUIElementSetMessagingTimeout(window, patience)
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(window, kAXTitleAttribute as CFString, &value) == .success else { return nil }
        return value as? String
    }

    static func historyDocument(_ url: URL) -> PickerHistoryDocument {
        let identity = SHA256.hash(data: Data(url.path.utf8))
            .map { String(format: "%02x", $0) }.joined()
        return PickerHistoryDocument(identity: identity, name: url.lastPathComponent)
    }

    /// Where the caret's line is, and its window, from the top left. Only positions are asked for, never the
    /// text. An app that answers late or with a place outside its window counts as not saying.
    static func writingLine(of app: NSRunningApplication) -> (bounds: CGRect, window: CGRect?)? {
        guard AXIsProcessTrusted() else { return nil }
        let element = AXUIElementCreateApplication(app.processIdentifier)
        AXUIElementSetMessagingTimeout(element, linePatience)
        var focused: CFTypeRef?, selected: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, kAXFocusedUIElementAttribute as CFString, &focused) == .success,
              let focused, CFGetTypeID(focused) == AXUIElementGetTypeID() else { return nil }
        let field = focused as! AXUIElement
        AXUIElementSetMessagingTimeout(field, linePatience)
        var range = CFRange()
        guard AXUIElementCopyAttributeValue(field, kAXSelectedTextRangeAttribute as CFString, &selected) == .success,
              let selected, CFGetTypeID(selected) == AXValueGetTypeID(),
              AXValueGetValue(selected as! AXValue, .cfRange, &range),
              range.location >= 0, range.length >= 0 else {
            readyText(of: app)
            return nil
        }
        // A selection of several lines counts by its last: the citation goes after it. The letter after the caret
        // is on its line. TextEdit answers for the caret itself with the line above.
        let end = range.location + range.length
        var line = bounds(of: CFRange(location: end, length: 1), in: field)
        if line == nil, end > 0, var last = bounds(of: CFRange(location: end - 1, length: 1), in: field) {
            // At the end of the text the caret can stand on a line of its own, below the last letter.
            if let now = number(kAXInsertionPointLineNumberAttribute, of: field), let before = lineNumber(end - 1, in: field),
               now > before { last.origin.y += last.height }
            line = last
        }
        line = line ?? bounds(of: CFRange(location: end, length: 0), in: field)
        guard let line else { return nil }
        let window = bounds(of: app)
        guard window?.insetBy(dx: -1, dy: -1).contains(CGPoint(x: line.midX, y: line.midY)) != false else { return nil }
        return (line, window)
    }

    /// The first answer of an app takes 30 to 60 ms, and every one after it less than one.
    private static let linePatience: Float = 0.1

    private static func number(_ attribute: String, of field: AXUIElement) -> Int? {
        var value: CFTypeRef?
        return AXUIElementCopyAttributeValue(field, attribute as CFString, &value) == .success ? value as? Int : nil
    }

    private static func lineNumber(_ index: Int, in field: AXUIElement) -> Int? {
        var value: CFTypeRef?
        return AXUIElementCopyParameterizedAttributeValue(field, kAXLineForIndexParameterizedAttribute as CFString,
                                                          index as CFNumber, &value) == .success ? value as? Int : nil
    }

    private static func bounds(of range: CFRange, in field: AXUIElement) -> CGRect? {
        var range = range, answer: CFTypeRef?, line = CGRect.zero
        guard let parameter = AXValueCreate(.cfRange, &range),
              AXUIElementCopyParameterizedAttributeValue(field, kAXBoundsForRangeParameterizedAttribute as CFString,
                                                         parameter, &answer) == .success,
              let answer, CFGetTypeID(answer) == AXValueGetTypeID(), AXValueGetValue(answer as! AXValue, .cgRect, &line),
              line.height >= 4, line.height <= 200, line.minX.isFinite, line.minY.isFinite, line.width.isFinite else { return nil }
        return line
    }

    static func bounds(of app: NSRunningApplication) -> CGRect? {
        guard let window = focusedWindow(of: app) else { return nil }
        var position: CFTypeRef?
        var size: CFTypeRef?
        var point = CGPoint.zero
        var extent = CGSize.zero
        guard AXUIElementCopyAttributeValue(window, kAXPositionAttribute as CFString, &position) == .success,
              AXUIElementCopyAttributeValue(window, kAXSizeAttribute as CFString, &size) == .success,
              let position, let size, CFGetTypeID(position) == AXValueGetTypeID(), CFGetTypeID(size) == AXValueGetTypeID(),
              AXValueGetValue(position as! AXValue, .cgPoint, &point),
              AXValueGetValue(size as! AXValue, .cgSize, &extent) else { return nil }
        return CGRect(origin: point, size: extent)
    }
}

extension AccessibilityWindow {
    /// A short range in the original focused editor, never clipboard contents.
    @MainActor struct TextDestination {
        let app: NSRunningApplication
        let window: AXUIElement
        let field: AXUIElement
        let selection: CFRange
        let context: CFRange
        let documentLength: Int
        let text: NSString

        private static func selection(in field: AXUIElement) -> CFRange? {
            var range = CFRange()
            guard let selected = ask(field, kAXSelectedTextRangeAttribute).value,
                  CFGetTypeID(selected) == AXValueGetTypeID(),
                  AXValueGetValue(selected as! AXValue, .cfRange, &range),
                  range.location >= 0, range.length >= 0 else { return nil }
            return range
        }

        private static func string(_ field: AXUIElement, _ range: CFRange) -> NSString? {
            var range = range
            var value: CFTypeRef?
            guard let parameter = AXValueCreate(.cfRange, &range),
                  AXUIElementCopyParameterizedAttributeValue(field, kAXStringForRangeParameterizedAttribute as CFString,
                      parameter, &value) == .success,
                  let string = value as? NSString, string.length == range.length else { return nil }
            return string
        }

        /// A known text editor that failed to supply a range is different from
        /// a destination with no text interface (for example, a document bridge).
        static func capture(_ app: NSRunningApplication) -> (TextDestination?, PickerDocument?) {
            guard app.isActive, let window = focusedWindow(of: app),
                  let focused = ask(AXUIElementCreateApplication(app.processIdentifier), kAXFocusedUIElementAttribute).value,
                  CFGetTypeID(focused) == AXUIElementGetTypeID() else { return (nil, .unavailable) }
            let field = focused as! AXUIElement
            guard ask(field, kAXSubroleAttribute).value as? String != "AXSecureTextField" else { return (nil, .unavailable) }
            guard ask(field, kAXRoleAttribute).value as? String == kAXTextAreaRole else { return (nil, nil) }
            guard let selection = Self.selection(in: field), selection.length <= 4096,
                  let length = number(kAXNumberOfCharactersAttribute, of: field),
                  length >= selection.length, selection.location <= length - selection.length else { return (nil, .unavailable) }
            let start = max(0, selection.location - 2048)
            let end = min(length - selection.length - selection.location, 2048) + selection.location + selection.length
            let context = CFRange(location: start, length: end - start)
            guard context.length > 0 else { return (nil, nil) }
            guard let text = Self.string(field, context) else { return (nil, .unavailable) }
            let target = TextDestination(app: app, window: window, field: field, selection: selection,
                                         context: context, documentLength: length, text: text)
            return (target, target.document)
        }

        var document: PickerDocument {
            let at = selection.location - context.location
            let before = text.substring(to: at).components(separatedBy: .newlines).last ?? ""
            let after = text.substring(from: at + selection.length).components(separatedBy: .newlines).first ?? ""
            let selected = selection.length > 0 ? text.substring(with: NSRange(location: at, length: selection.length)) : nil
            return .text(after: after, before: before, selected: selected)
        }

        private func matches(_ range: CFRange) -> Bool {
            guard app.isActive, let current = focusedWindow(of: app), CFEqual(window, current),
                  let focused = ask(AXUIElementCreateApplication(app.processIdentifier), kAXFocusedUIElementAttribute).value,
                  CFEqual(focused, field), let selected = Self.selection(in: field),
                  selected.location == range.location, selected.length == range.length,
                  number(kAXNumberOfCharactersAttribute, of: field) == documentLength,
                  let now = Self.string(field, context) else { return false }
            return now.compare(text as String, options: .literal) == .orderedSame
        }

        /// Select only the verified range. Never fall through to key events after a failure.
        func replace(_ over: PickerOver, with replacement: String) -> DeliveryEffect {
            let before = Int(clamping: over.before), after = Int(clamping: over.after)
            let at = selection.location - context.location
            guard before <= at, after <= context.length - at - selection.length,
                  selection.length == 0 || (before == 0 && after == 0), !over.text.isEmpty else { return .stopped }
            var range = CFRange(location: selection.location - before, length: selection.length + before + after)
            let original = text.substring(with: NSRange(location: at - before, length: range.length))
            guard original.utf16.elementsEqual(over.text.utf16), matches(selection) else { return .stopped }
            if selection.length == 0 {
                guard let value = AXValueCreate(.cfRange, &range),
                      AXUIElementSetAttributeValue(field, kAXSelectedTextRangeAttribute as CFString, value) == .success else { return .stopped }
            }
            guard matches(range) else { return .stopped }
            let result = AXUIElementSetAttributeValue(field, kAXSelectedTextAttribute as CFString, replacement as CFString)
            guard result == .success else {
                return result == .cannotComplete ? .unknown(uncertainty: .noAnswer) : .stopped
            }
            let written = CFRange(location: range.location, length: replacement.utf16.count)
            guard let now = Self.string(field, written), (now as String).utf16.elementsEqual(replacement.utf16) else {
                return .unknown(uncertainty: .noAnswer)
            }
            return .pasteSent
        }
    }
}
