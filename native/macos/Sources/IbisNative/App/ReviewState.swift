import AppKit
import CIbisNative

/// Puts the app into one named state for a screenshot, then prints where to
/// capture it, so `scripts/native-macos.sh shots` can: `ready WINDOW` for one
/// window, or `ready rect X,Y,W,H` for the picker with its Peek or popover.
@MainActor
enum ReviewState: String, CaseIterable {
    case results, search, draft, details, peek
    case copyReason = "copy-reason"
    case noticeOffer = "notice-offer"
    case noMatches = "no-matches"
    case larger, choose
    case settingsStart = "settings-start"
    case settingsOpening = "settings-opening"
    case settingsAppearance = "settings-appearance"
    case settingsLibrary = "settings-library"

    static let requested: ReviewState? = {
        let arguments = CommandLine.arguments
        return arguments.firstIndex(of: "--state").flatMap { index in
            arguments.indices.contains(index + 1) ? ReviewState(rawValue: arguments[index + 1]) : nil
        }
    }()

    private var settingsPane: SettingsPane? {
        switch self {
        case .settingsStart: .start
        case .settingsOpening: .general
        case .settingsAppearance: .appearance
        case .settingsLibrary: .library
        default: nil
        }
    }

    func run(panel: PickerPanel, settings: NativeSettingsWindow) async {
        // Every shot on the built-in display, at its 2x scale.
        let screen = NSScreen.screens.first { screen in
            (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID)
                .map { CGDisplayIsBuiltin($0) != 0 } ?? false
        } ?? NSScreen.main
        if let settingsPane {
            NSApp.setActivationPolicy(.regular)
            NSApp.activate(ignoringOtherApps: true)
            settings.show(settingsPane)
            if let window = settings.window, let area = screen?.visibleFrame {
                window.setFrameOrigin(NSPoint(x: area.midX - window.frame.width / 2,
                                              y: area.midY - window.frame.height / 2))
            }
            await pause(900)
            guard let window = settings.window else { return }
            report("\(window.windowNumber)")
            return
        }
        let store = panel.store
        trace("start")
        // An invented app to paste into, never the one in front.
        let id = self == .copyReason ? "com.apple.Preview" : "com.apple.TextEdit"
        let name = self == .copyReason ? "Preview" : "TextEdit"
        let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: id)
        store.pinnedDestination = (name, app.map { NSWorkspace.shared.icon(forFile: $0.path) },
                                   self == .copyReason ? IbisCopyOnly : IbisPasted)
        panel.pinned = (id, name, screen)
        panel.summon()
        backdrop(behind: panel)
        await settle(store)
        // The same format in every shot, whichever app is in front.
        if self != .choose { store.useFormatOnce("apa") }
        switch self {
        case .results: store.type("invented")
        case .search, .copyReason: store.type("shore")
        case .noticeOffer:
            store.type("shore")
            store.offerNotices([.openAtLogin], completedDeliveries: 3)
        case .noMatches: store.type("zzqxv")
        case .larger: store.changeSize(50); store.type("invented"); store.showNumbers(true)
        case .draft, .details:
            store.type("shore")
            await settle(store)
            store.add()
            await settle(store)
            if let first = store.added.first {
                store.changeDetails(first.row.id, to: first.details.with(locator: Locator(term: .page, value: "417")))
            }
            await settle(store)
            store.type(self == .draft ? "tide" : "")
            await settle(store)
            if self == .draft {
                panel.dismiss()
                panel.summon()
                await settle(store)
                guard store.resumed != nil else {
                    FileHandle.standardError.write(Data("draft did not resume\n".utf8))
                    return
                }
            } else if let first = store.added.first {
                store.edit(first.row.id)
            }
        case .peek:
            store.type("shore")
            await settle(store)
            store.togglePeek()
        default: break
        }
        await settle(store)
        await pause(500)
        guard columnsLineUp(store), resultsFit(panel) else { exit(1) }
        if self == .larger, store.resultsLayout.maximumOffset > 0, !(await checkArrowReveal(panel)) { exit(1) }
        report(area(of: NSApp.windows.filter {
            $0.isVisible && $0.level >= .floating && $0 !== Self.backdropWindow && !$0.className.contains("StatusBar")
        }))
    }

    /// An invented shoreline behind the picker, so a shot shows the glass over
    /// the same picture every time and never what is on the person's screen.
    private func backdrop(behind panel: NSWindow) {
        guard let screen = panel.screen ?? NSScreen.main else { return }
        let window = NSWindow(contentRect: screen.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        window.level = NSWindow.Level(rawValue: NSWindow.Level.floating.rawValue - 1)
        window.ignoresMouseEvents = true
        window.isOpaque = true
        window.collectionBehavior = [.canJoinAllSpaces, .ignoresCycle]
        let view = NSView()
        view.wantsLayer = true
        let gradient = CAGradientLayer()
        gradient.colors = [NSColor(red: 0.18, green: 0.50, blue: 0.69, alpha: 1).cgColor,
                           NSColor(red: 0.50, green: 0.72, blue: 0.79, alpha: 1).cgColor,
                           NSColor(red: 0.91, green: 0.83, blue: 0.68, alpha: 1).cgColor]
        gradient.startPoint = CGPoint(x: 0.1, y: 1)
        gradient.endPoint = CGPoint(x: 0.9, y: 0)
        view.layer = gradient
        window.contentView = view
        window.orderFront(nil)
        Self.backdropWindow = window
    }

    private static var backdropWindow: NSWindow?

    /// The windows' union in screen points from the top left, as `screencapture -R` takes it.
    private func area(of windows: [NSWindow]) -> String {
        let union = windows.map(\.frame).reduce(CGRect.null) { $0.union($1) }.insetBy(dx: -24, dy: -24)
        let top = NSScreen.screens.first?.frame.maxY ?? union.maxY
        return "rect \(Int(union.minX)),\(Int(top - union.maxY)),\(Int(union.width)),\(Int(union.height))"
    }

    private func report(_ place: String) {
        trace("ready")
        print("ready \(place)")
        fflush(stdout)
    }

    /// Waits up to 15 s for the engine to catch up, and says so when it never does.
    private func settle(_ store: PickerStore) async {
        await pause(150)
        for _ in 0..<300 {
            if store.settled && !store.isChangingFormat {
                trace("settled")
                return
            }
            await pause(50)
        }
        trace("settle timeout")
        FileHandle.standardError.write(Data("settle timeout \(rawValue)\n".utf8))
    }

    /// A dense fixture in the larger-text shot must visibly reveal both ends.
    private func checkArrowReveal(_ panel: PickerPanel) async -> Bool {
        let store = panel.store
        guard let first = store.rows.first?.id, let last = store.rows.last?.id else { return false }
        panel.focusSearch()
        for (item, arrow, key) in [(last, "\u{f701}", UInt16(125)), (first, "\u{f700}", UInt16(126))] {
            for _ in store.rows.dropFirst() {
                guard let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                                   windowNumber: panel.windowNumber, context: nil, characters: arrow,
                                                   charactersIgnoringModifiers: arrow, isARepeat: false, keyCode: key)
                else { return false }
                panel.sendEvent(event)
            }
            await settle(store)
            await pause(250)
            let layout = store.resultsLayout
            guard store.highlight == item, store.revealRequest == nil, layout.visibleRows.contains(item),
                  let clip = store.anchors[.results], let row = store.anchors[.selectedRow],
                  row.minY >= clip.minY - 0.5, row.maxY <= clip.maxY + 0.5 else {
                trace("reveal mismatch for \(item.key), offset \(layout.offset), "
                      + "viewport \(store.anchors[.results].debugDescription), row \(store.anchors[.selectedRow].debugDescription)")
                return false
            }
            trace("arrow revealed \(item.key), offset \(layout.offset), row \(row.minY)...\(row.maxY) in \(clip.minY)...\(clip.maxY)")
        }
        return panel.searchField?.hasFocus == true
    }

    /// Compare the planned viewport with the drawn controls on a real display.
    private func resultsFit(_ panel: PickerPanel) -> Bool {
        let store = panel.store
        guard store.showsList else { return true }
        let bounds = CGRect(origin: .zero, size: panel.frame.size).insetBy(dx: -0.5, dy: -0.5)
        let expected = store.resultsLayout.viewport
        let anchors = store.anchors
        let controls: [PickerStore.Anchor] = [.query, .format, .delivery, .actions]
        guard let results = anchors[.results], abs(results.minY - expected.minY) <= 0.5,
              abs(results.height - expected.height) <= 0.5,
              controls.allSatisfy({ anchors[$0].map { bounds.contains($0) } == true }) else {
            FileHandle.standardError.write(Data("results layout mismatch \(rawValue)\n".utf8))
            return false
        }
        if store.problem != nil {
            guard let status = anchors[.status], let delivery = anchors[.delivery],
                  results.maxY <= status.minY + 0.5, status.maxY <= delivery.minY + 0.5 else {
                FileHandle.standardError.write(Data("status layout mismatch \(rawValue)\n".utf8))
                return false
            }
        }
        return true
    }

    /// The grid holds when the search glyph sits centred over the first row's
    /// icon and the query starts where its title does, within half a point.
    private func columnsLineUp(_ store: PickerStore) -> Bool {
        let anchors = store.anchors
        guard let icon = anchors[.rowIcon], let title = anchors[.rowTitle], let query = anchors[.query],
              let field = store.searchField else { return true }
        // The query's first character sits inside the field by the cell's own inset.
        let start = query.minX + (field.cell?.titleRect(forBounds: field.bounds).minX ?? 0)
        let glyph = anchors[.glyph]?.midX ?? icon.midX
        let line = String(format: "columns %@ glyph=%.1f icon=%.1f query=%.1f title=%.1f\n",
                          rawValue, glyph, icon.midX, start, title.minX)
        FileHandle.standardError.write(Data(line.utf8))
        guard abs(glyph - icon.midX) <= 0.5, abs(start - title.minX) <= 0.5 else {
            FileHandle.standardError.write(Data("column mismatch \(rawValue)\n".utf8))
            return false
        }
        return true
    }

    /// Milliseconds since launch beside each step, for a state that stalls.
    private func trace(_ step: String) {
        let elapsed = Int(Date().timeIntervalSince(Self.launched) * 1000)
        FileHandle.standardError.write(Data("trace \(rawValue) +\(elapsed)ms \(step)\n".utf8))
    }

    private static let launched = Date()

    private func pause(_ milliseconds: Int) async { try? await Task.sleep(for: .milliseconds(milliseconds)) }
}
