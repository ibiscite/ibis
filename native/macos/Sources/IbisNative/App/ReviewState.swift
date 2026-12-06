import AppKit
import CIbisNative

/// Puts the app into one named state for a screenshot, then prints where to
/// capture it, so `scripts/native-macos.sh shots` can: `ready WINDOW` for one
/// window, or `ready rect X,Y,W,H` for the picker with its Peek or popover.
@MainActor
enum ReviewState: String, CaseIterable {
    // Append new cases so existing review codes stay stable within each surface.
    case results, search, draft, details, peek
    case copyReason = "copy-reason"
    case noticeOffer = "notice-offer"
    case noMatches = "no-matches"
    case larger, choose
    case missingLibrary = "missing-library"
    case unreadableLibrary = "unreadable-library"
    case practice
    case refusedPaste = "refused-paste"
    case permission = "permission"
    case settingsGeneral = "settings-general"
    case settingsAppearance = "settings-appearance"
    case settingsLibrary = "settings-library"
    case settingsGeneralLarger = "settings-general-larger"
    case settingsAppearanceLarger = "settings-appearance-larger"
    case settingsLibraryLarger = "settings-library-larger"
    case settingsIncreaseContrast = "settings-increase-contrast"
    case settingsRightToLeft = "settings-right-to-left"
    case settingsEngineFailure = "settings-engine-failure"
    case settingsGeneralIncreaseContrast = "settings-general-increase-contrast"

    case reloading
    case permissionGuide = "permission-guide"
    case settingsSearch = "settings-search"
    case settingsUpdates = "settings-updates"
    case settingsUpdatesReady = "settings-updates-ready"
    case welcomeLibrary = "welcome-library"
    case welcomePaste = "welcome-paste"
    case welcomeShortcut = "welcome-shortcut"
    case welcomeTry = "welcome-try"

    case empty, chosen, palette, welcome
    case formatPopover = "format-popover"

    private struct ScenarioList: Decodable {
        var format: String
        var scenarios: [Scenario]
    }

    private struct Scenario: Decodable {
        var id: String
        var library: String
        var query: String?
        var queries: [String]?
        var add: [String]?
        var formatQuery: String?
        var actionQuery: String?
    }

    private static let scenarioList: ScenarioList? = {
        guard let file = ProcessInfo.processInfo.environment["IBIS_REVIEW_SCENARIOS"], !file.isEmpty else { return nil }
        do {
            return try JSONDecoder().decode(ScenarioList.self, from: Data(contentsOf: URL(fileURLWithPath: file)))
        } catch {
            FileHandle.standardError.write(Data("Cannot read review scenarios.\n".utf8))
            exit(1)
        }
    }()

    private enum Surface: String {
        case picker, settings
        case firstRun = "first-run"

        var label: (name: String, prefix: String) {
            switch self {
            case .picker: ("Picker", "P")
            case .settings: ("Settings", "S")
            case .firstRun: ("First run", "F")
            }
        }
    }

    private enum Fixture: String {
        case library, none, missing, unreadable, blockedProfile
    }

    private enum Display: String {
        case standard
        case increaseContrast = "increase-contrast"
        case rightToLeft = "right-to-left"
    }

    private var display: Display {
        switch self {
        case .settingsIncreaseContrast, .settingsGeneralIncreaseContrast: .increaseContrast
        case .settingsRightToLeft: .rightToLeft
        default: .standard
        }
    }

    private enum Capture: String {
        case rect, window
    }

    private var surface: Surface {
        if settingsPane != nil { return .settings }
        switch self {
        case .choose, .practice, .permission, .permissionGuide: return .firstRun
        default: return welcomeStep == nil ? .picker : .firstRun
        }
    }

    /// The Welcome window's step a state shows.
    private var welcomeStep: OnboardingStepId? {
        switch self {
        case .welcome, .welcomeLibrary: .library
        case .welcomePaste: .paste
        case .welcomeShortcut: .shortcut
        case .welcomeTry: .try
        default: nil
        }
    }

    private var fixture: Fixture {
        if let scenario = Self.scenarioList?.scenarios.first(where: { $0.id == rawValue }) {
            return scenario.library == "ready" ? .library : Fixture(rawValue: scenario.library) ?? .none
        }
        switch self {
        case .choose, .practice, .permission, .permissionGuide,
             .welcome, .welcomeLibrary, .welcomePaste, .welcomeShortcut, .welcomeTry: return .none
        case .missingLibrary: return .missing
        case .unreadableLibrary: return .unreadable
        case .settingsEngineFailure: return .blockedProfile
        default: return .library
        }
    }

    private var capture: Capture { settingsPane == nil && welcomeStep == nil ? .rect : .window }

    static let requested: ReviewState? = {
        let arguments = CommandLine.arguments
        // The app's existing review dispatch also serves the capture manifest.
        if arguments.contains("--list-review-states") {
            var counts: [Surface: Int] = [:]
            for state in allCases {
                let surface = state.surface
                let label = surface.label
                counts[surface, default: 0] += 1
                let code = label.prefix + String(counts[surface, default: 0])
                print([state.rawValue, surface.rawValue, state.fixture.rawValue,
                       state.capture.rawValue, code, label.name, state.display.rawValue].joined(separator: "\t"))
            }
            exit(0)
        }
        return arguments.firstIndex(of: "--state").flatMap { index in
            arguments.indices.contains(index + 1) ? ReviewState(rawValue: arguments[index + 1]) : nil
        }
    }()

    private static let reloadCapture = AsyncStream<Void>.makeStream()

    static func pickerOpen(using engine: EngineClient) -> ((PickerOpenRequest) async throws -> PickerOpenResult)? {
        guard requested == .reloading else { return nil }
        return { request in
            let opened = try await engine.open(request)
            if request.reload == true {
                // The capture runner ends this process after taking the in-flight shot.
                var capture = reloadCapture.stream.makeAsyncIterator()
                _ = await capture.next()
                try Task.checkCancellation()
            }
            return opened
        }
    }

    private var settingsPane: SettingsPane? {
        switch self {
        case .settingsGeneral, .settingsGeneralLarger, .settingsEngineFailure, .settingsGeneralIncreaseContrast,
             .settingsSearch: .general
        case .settingsAppearance, .settingsAppearanceLarger, .settingsIncreaseContrast, .settingsRightToLeft: .appearance
        case .settingsLibrary, .settingsLibraryLarger: .libraries
        case .settingsUpdates, .settingsUpdatesReady: .updates
        default: nil
        }
    }

    /// An invented updater for the Updates review states: builds without Sparkle have none.
    var updateStatus: UpdateStatus? {
        let phase: UpdateStatus.Phase
        switch self {
        case .settingsUpdates: phase = .downloading(version: "0.5", fraction: 0.4)
        case .settingsUpdatesReady: phase = .ready(version: "0.5")
        default: return nil
        }
        return UpdateStatus(phase: phase, automatic: true, check: { false }, install: {}, restart: { false },
                            canRestart: { true }, setAutomatic: { _ in })
    }

    private var largerSettings: Bool {
        switch self {
        case .settingsGeneralLarger, .settingsAppearanceLarger, .settingsLibraryLarger: true
        default: false
        }
    }

    func run(panel: PickerPanel, settings: NativeSettingsWindow, welcome: () -> WelcomeWindow) async {
        trace("start")
        // Every shot on the built-in display, at its 2x scale.
        let screen = NSScreen.screens.first { screen in
            (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID)
                .map { CGDisplayIsBuiltin($0) != 0 } ?? false
        } ?? NSScreen.main
        if self == .permissionGuide {
            Self.guide = PermissionGuide()
            let guide = Self.guide!.showForReview()
            backdrop(behind: guide)
            await waitFor("the guide on screen") { guide.isVisible && guide.occlusionState.contains(.visible) }
            try? await Task.sleep(for: .milliseconds(400))
            if let area = area(of: [guide]) { report(area) }
            return
        }
        if self == .permission {
            let alert = PermissionHelper.shared.showForReview()
            backdrop(behind: alert)
            // AppKit draws the alert in a window server window of its own, so find it there.
            var previous: CGRect?
            var shown: CGRect?
            await waitFor("the alert on screen") {
                let pid = ProcessInfo.processInfo.processIdentifier
                let list = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]] ?? []
                let frame = list.first { entry in
                    entry[kCGWindowOwnerPID as String] as? Int32 == pid
                        && entry[kCGWindowLayer as String] as? Int == Int(NSWindow.Level.modalPanel.rawValue)
                }.flatMap { ($0[kCGWindowBounds as String] as? NSDictionary).flatMap { CGRect(dictionaryRepresentation: $0) } }
                defer { previous = frame }
                guard let frame, frame == previous else { return false }
                shown = frame
                return true
            }
            if let shown {
                let area = shown.insetBy(dx: -24, dy: -24)
                report("rect \(Int(area.minX)),\(Int(area.minY)),\(Int(area.width)),\(Int(area.height))")
            }
            return
        }
        if let welcomeStep {
            NSApp.setActivationPolicy(.regular)
            NSApp.activate(ignoringOtherApps: true)
            let welcome = welcome()
            welcome.showWindow(nil)
            welcome.progress.index = welcome.progress.steps.firstIndex { $0.id == welcomeStep } ?? 0
            guard let window = welcome.window else { return }
            if let area = screen?.visibleFrame {
                window.setFrameOrigin(NSPoint(x: area.midX - window.frame.width / 2,
                                              y: area.midY - window.frame.height / 2))
            }
            await waitFor("the Welcome window to load", timeout: .seconds(30)) { welcome.loadForReview() }
            _ = await readyWindows { [window] }
            report("\(window.windowNumber)")
            return
        }
        if let settingsPane {
            NSApp.setActivationPolicy(.regular)
            NSApp.activate(ignoringOtherApps: true)
            settings.show(settingsPane)
            guard let window = settings.window else { return }
            if let area = screen?.visibleFrame {
                window.setFrameOrigin(NSPoint(x: area.midX - window.frame.width / 2,
                                              y: area.midY - window.frame.height / 2))
            }
            if display == .increaseContrast, !NSWorkspace.shared.accessibilityDisplayShouldIncreaseContrast {
                trace("Increase Contrast is off")
                exit(1)
            }
            if display == .rightToLeft, window.contentView?.userInterfaceLayoutDirection != .rightToLeft {
                trace("right-to-left layout is off")
                exit(1)
            }
            if self == .settingsEngineFailure {
                await waitFor("the Settings read to fail") { settings.reviewReadFailed }
            } else {
                await waitFor("Settings to load", timeout: .seconds(30)) { settings.loadForReview() }
            }
            if largerSettings {
                guard ProcessInfo.processInfo.environment["IBIS_CONFIG_DIR"]?.hasPrefix("/") == true else {
                    trace("Larger Text capture requires an isolated settings directory")
                    exit(1)
                }
                settings.useLargerTextForReview()
                await waitFor("Larger Text to apply", timeout: .seconds(30)) { settings.reviewTextSize == true }
            }
            if self == .settingsSearch {
                // A query that finds rows on more than one pane.
                settings.searchForReview("paste")
                await waitFor("search results") { !settings.reviewMatches.isEmpty }
            }
            _ = await readyWindows { [window] }
            report("\(window.windowNumber)")
            return
        }
        let store = panel.store
        let scenario = Self.scenarioList?.scenarios.first { $0.id == rawValue }
        // An invented app to paste into, never the one in front.
        let id = self == .copyReason ? "com.apple.Preview" : "com.apple.TextEdit"
        let name = self == .copyReason ? "Preview" : "TextEdit"
        let app = NSWorkspace.shared.urlForApplication(withBundleIdentifier: id)
        let decision = switch self {
        case .copyReason: IbisCopyOnly
        case .refusedPaste: IbisSecureField
        default: IbisPasted
        }
        store.pinnedDestination = (name, app.map { NSWorkspace.shared.icon(forFile: $0.path) }, decision)
        panel.pinned = (id, name, screen)
        // Keep the captured panel open if another app becomes active.
        panel.choosingLibrary = true
        panel.summon()
        backdrop(behind: panel)
        await settle(store)
        // The same format in every shot, whichever app is in front.
        if store.libraryReady { store.useFormatOnce(Self.scenarioList?.format ?? "apa") }
        switch self {
        case .empty:
            await settle(store)
            await checkHeightSteps(panel, search: Self.scenarioList?.scenarios.first { $0.id == "results" }?.query ?? "invented")
        case .results: store.type(scenario?.query ?? "invented")
        case .chosen:
            for query in scenario?.add ?? [] {
                store.type(query)
                await settle(store)
                store.add()
                await settle(store)
            }
            guard store.sections.first?.kind == .chosen, store.added.count >= 2 else { exit(1) }
        case .formatPopover:
            store.type(scenario?.query ?? "shore")
            await settle(store)
            Self.formatPreviewReady = false
            store.openFormatMenu()
            await waitFor("the format popover to render its preview") { Self.formatPreviewReady }
        case .palette:
            store.type(scenario?.query ?? "shore")
            await settle(store)
            store.run(.actions)
            await settle(store)
            store.type(scenario?.actionQuery ?? "open")
            await settle(store)
            guard store.inPalette, !store.showsFooter else { exit(1) }
        case .search, .copyReason, .refusedPaste: store.type("shore")
        case .noticeOffer:
            store.type("shore")
            store.offerNotices([.openAtLogin], completedDeliveries: 3)
        case .reloading: store.type("shore")
        case .noMatches:
            let queries = scenario?.queries ?? ["shore", "zzqxv"]
            guard queries.count == 2 else { exit(1) }
            store.type(queries[0])
            await settle(store)
            await waitFor("search results to lay out") { resultsFit(panel) }
            let priorFrame = panel.frame
            store.type(queries[1])
            await settle(store)
            await waitFor("the same frame and the no matches heading") {
                store.screen?.empty?.kind == .noMatches && panel.frame == priorFrame
                    && store.anchors[.delivery] == nil
            }
        case .practice:
            store.startReviewPractice()
            await settle(store)
            store.type("lantern")
            await settle(store)
            guard store.practiceResult?.preview != nil else { trace("practice preview missing"); return }
        case .missingLibrary:
            guard store.screen?.empty?.kind == .missing else { trace("missing library state absent"); return }
        case .unreadableLibrary:
            guard store.screen?.empty?.kind == .unreadable else { trace("unreadable library state absent"); return }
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
            store.type(scenario?.query ?? "shore")
            await settle(store)
            store.togglePeek()
        default: break
        }
        await settle(store)
        await waitFor("picker layout") { resultsFit(panel) }
        if scenario != nil {
            let expanded = self != .empty && self != .missingLibrary
            await waitFor("review frame dimensions") {
                expectedFrame(panel, expanded: expanded)
            }
        }
        if self == .reloading {
            await waitFor("focused footer") {
                panel.keyboardFocus?.wrappedValue = .format
                return panel.keyboardFocus?.wrappedValue == .format && store.searchField?.hasFocus == false
            }
            let height = panel.frame.height
            store.reload()
            await waitFor("the reloading footer") {
                store.isOpening && store.anchors[.delivery] != nil
                    && panel.keyboardFocus?.wrappedValue == .format && panel.frame.height == height
            }
        }
        guard columnsLineUp(store) else { exit(1) }
        if self == .larger, store.resultsLayout.maximumOffset > 0, !(await checkArrowReveal(panel)) { exit(1) }
        if self == .refusedPaste, store.engineNotice?.kind != .copy {
            trace("paste refusal notice missing")
            return
        }
        let windows = await readyWindows {
            let windows = NSApp.windows.filter {
                $0.isVisible && $0.level >= .floating && !$0.className.contains("StatusBar")
            }
            guard windows.contains(panel) else { return [] }
            if self == .peek, !windows.contains(where: { $0 is PeekPanel }) { return [] }
            if self == .details || self == .formatPopover, !windows.contains(where: { $0 !== panel }) { return [] }
            return windows
        }
        guard let place = area(of: windows) else { return }
        report(place)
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
    private static var guide: PermissionGuide?

    /// The windows' union in screen points from the top left, as `screencapture -R` takes it.
    private func area(of windows: [NSWindow]) -> String? {
        guard !windows.isEmpty else { return nil }
        let union = windows.map(\.frame).reduce(CGRect.null) { $0.union($1) }.insetBy(dx: -24, dy: -24)
        let top = NSScreen.screens.first?.frame.maxY ?? union.maxY
        return "rect \(Int(union.minX)),\(Int(top - union.maxY)),\(Int(union.width)),\(Int(union.height))"
    }

    private func report(_ place: String) {
        trace("ready")
        print("ready \(place)")
        fflush(stdout)
    }

    private func settle(_ store: PickerStore) async {
        await waitFor("the picker engine") {
            if !store.isOpening, let problem = store.clientProblem {
                trace(problem)
                exit(1)
            }
            return store.settled && !store.isChangingFormat
        }
        trace("settled")
    }

    private func waitFor(_ step: String, timeout: Duration = .seconds(15), _ condition: () -> Bool) async {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        repeat {
            if condition() { return }
            try? await Task.sleep(for: .milliseconds(25))
        } while clock.now < deadline
        trace("timeout waiting for \(step)")
        exit(1)
    }

    /// Wait for layout and for the WindowServer to show the same opaque,
    /// positioned windows on successive samples. Glass needs its backdrop too.
    private func readyWindows(_ select: () -> [NSWindow]) async -> [NSWindow] {
        var ready: [NSWindow] = []
        var previous: [Int: CGRect] = [:]
        await waitFor("visible review windows") {
            let windows = select()
            var visible = windows
            if let backdrop = Self.backdropWindow { visible.append(backdrop) }
            for window in visible {
                window.contentView?.layoutSubtreeIfNeeded()
                window.displayIfNeeded()
            }
            CATransaction.flush()
            let onScreen = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]]
            let ids = Set(visible.map(\.windowNumber))
            var frames: [Int: CGRect] = [:]
            for entry in onScreen ?? [] {
                guard let id = entry[kCGWindowNumber as String] as? Int, ids.contains(id),
                      let alpha = entry[kCGWindowAlpha as String] as? Double, alpha >= 0.99,
                      let bounds = entry[kCGWindowBounds as String] as? NSDictionary,
                      let frame = CGRect(dictionaryRepresentation: bounds), !frame.isEmpty else { continue }
                frames[id] = frame
            }
            defer { previous = frames }
            guard !windows.isEmpty, frames.count == visible.count, frames == previous else { return false }
            ready = windows
            return true
        }
        return ready
    }

    private func expectedFrame(_ panel: PickerPanel, expanded: Bool) -> Bool {
        let height = expanded ? LayoutTokens.pickerResultsHeight : LayoutTokens.pickerEmptyHeight
        return abs(panel.frame.width - CGFloat(LayoutTokens.pickerMacWidth)) <= 0.5
            && abs(panel.frame.height - CGFloat(height)) <= 0.5
    }

    private func checkHeightSteps(_ panel: PickerPanel, search: String) async {
        let store = panel.store
        await waitFor("the fresh picker size") { expectedFrame(panel, expanded: false) }
        let openingFrame = panel.frame
        store.type(search)
        await settle(store)
        await waitFor("the expanded picker at the same top edge") {
            expectedFrame(panel, expanded: true) && abs(panel.frame.maxY - openingFrame.maxY) <= 0.5
        }
        store.startOver()
        await settle(store)
        await waitFor("the original frame after Start Over") { panel.frame == openingFrame }
    }

    static var reviewFormatQuery: String {
        scenarioList?.scenarios.first { $0.id == "format-popover" }?.formatQuery ?? ""
    }

    static var formatPreviewReady = false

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
            await waitFor("arrow to reveal \(item.key)") {
                let layout = store.resultsLayout
                guard store.highlight == item, store.revealRequest == nil, layout.visibleRows.contains(item),
                      let clip = store.anchors[.results], let row = store.anchors[.selectedRow],
                      row.minY >= clip.minY - 0.5, row.maxY <= clip.maxY + 0.5 else { return false }
                trace("arrow revealed \(item.key), offset \(layout.offset), row \(row.minY)...\(row.maxY) in \(clip.minY)...\(clip.maxY)")
                return true
            }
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
        var controls: [PickerStore.Anchor] = [.query]
        if store.showsFooter { controls += [.format, .actions] }
        if store.screen?.preview != nil { controls.append(.delivery) }
        guard let results = anchors[.results], abs(results.minY - expected.minY) <= 0.5,
              abs(results.height - expected.height) <= 0.5,
              controls.allSatisfy({ anchors[$0].map { bounds.contains($0) } == true }) else {
            return false
        }
        if let notice = store.engineNotice {
            guard let status = anchors[.status] else { return false }
            if notice.placement == .banner && status.maxY > results.minY + 0.5 { return false }
            if notice.placement == .preview && results.maxY > status.minY + 0.5 { return false }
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
}
