import AppKit
import Carbon
import CIbisNative
import PDFKit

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
    case settingsCiting = "settings-citing"
    case settingsShortcuts = "settings-shortcuts"
    case settingsAi = "settings-ai"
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
    case welcomeWriting = "welcome-writing"
    case welcomeLibrary = "welcome-library"
    case welcomePractice = "welcome-practice"
    case welcomeLanded = "welcome-landed"
    case welcomeRecording = "welcome-recording"
    case welcomeOffice = "welcome-office"
    case welcomeMoves = "welcome-moves"
    case welcomeSettings = "welcome-settings"
    case welcomeReady = "welcome-ready"

    case empty, chosen, palette, welcome
    case formatPopover = "format-popover"
    case settingsAbout = "settings-about"
    case settingsAboutLinks = "settings-about-links"
    case home
    case resultsOne = "results-one"
    case resultsMany = "results-many"
    case citationDetails = "citation-details"
    case chosenOne = "chosen-one"
    case chosenNoMatches = "chosen-no-matches"
    case resultsRightToLeft = "results-right-to-left"
    case peekPdf = "peek-pdf"
    case keyHints = "key-hints"
    case keyHelp = "key-help"
    case copyReceipt = "copy-receipt"
    case copyReceiptLong = "copy-receipt-long"
    case peekPdfFind = "peek-pdf-find"
    case scopeSuggestions = "scope-suggestions"
    case homeAdd = "home-add"
    case homeShare = "home-share"
    case homeShareDraft = "home-share-draft"
    case homeBibliography = "home-bibliography"
    case referenceAddition = "reference-addition"
    case citationVerification = "citation-verification"
    case citationVerificationFixed = "citation-verification-fixed"
    case homeReviewChanges = "home-review-changes"
    case homeCheckLibrary = "home-check-library"
    case menuBar = "menu-bar"
    case flaggedRow = "flagged-row"
    case demoLatex = "demo-latex"
    case demoMarkdown = "demo-markdown"
    case demoWord = "demo-word"
    case demoAi = "demo-ai"
    case demoPicker = "demo-picker"
    case demoTour = "demo-tour"
    case demoPresentation = "demo-presentation"
    case demoCheck = "demo-check"
    case demoShare = "demo-share"
    case demoAiEnd = "demo-ai-end"
    case demoOutput = "demo-output"
    case demoIntro = "demo-intro"
    case demoSlide = "demo-slide"
    case demoFit = "demo-fit"
    case demoWordWays = "demo-word-ways"
    case demoNotes = "demo-notes"
    case demoReveal = "demo-reveal"
    case resultsLongTitle = "results-long-title"
    case flaggedRowDifferentiate = "flagged-row-differentiate"
    case chosenReduceTransparency = "chosen-reduce-transparency"
    case opening
    case settingsObsidian = "settings-obsidian"
    case welcomeObsidian = "welcome-obsidian"
    case settingsShortcutConflict = "settings-shortcut-conflict"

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
        case picker, settings, home, demo
        case firstRun = "first-run"

        var label: (name: String, prefix: String) {
            switch self {
            case .picker: ("Picker", "P")
            case .settings: ("Settings", "S")
            case .firstRun: ("First run", "F")
            case .home: ("Ibis window", "H")
            case .demo: ("Demo", "D")
            }
        }
    }

    private enum Fixture: String {
        case library, pdf, none, missing, unreadable, blockedProfile, checkLibrary
    }

    private enum Display: String {
        case standard
        case increaseContrast = "increase-contrast"
        case rightToLeft = "right-to-left"
        case differentiate
        case reduceTransparency = "reduce-transparency"
    }

    private var display: Display {
        switch self {
        case .settingsIncreaseContrast, .settingsGeneralIncreaseContrast: .increaseContrast
        case .settingsRightToLeft, .resultsRightToLeft: .rightToLeft
        case .flaggedRowDifferentiate: .differentiate
        case .chosenReduceTransparency: .reduceTransparency
        default: .standard
        }
    }

    private enum Capture: String {
        case rect, window
    }

    private var surface: Surface {
        if settingsPane != nil { return .settings }
        switch self {
        case .home, .homeAdd, .homeShare, .homeShareDraft, .homeBibliography, .homeReviewChanges, .homeCheckLibrary: return .home
        case .demoLatex, .demoMarkdown, .demoWord, .demoAi, .demoAiEnd, .demoPicker, .demoTour, .demoPresentation, .demoCheck, .demoShare, .demoOutput, .demoIntro, .demoSlide, .demoFit, .demoWordWays,
             .demoNotes, .demoReveal: return .demo
        case .choose, .practice, .permission, .permissionGuide: return .firstRun
        default: return showsWelcome ? .firstRun : .picker
        }
    }

    private var showsWelcome: Bool {
        switch self {
        case .welcome, .welcomeLibrary, .welcomePractice, .welcomeLanded, .welcomeRecording, .welcomeWriting, .welcomeOffice, .welcomeObsidian, .welcomeMoves, .welcomeSettings, .welcomeReady: true
        default: false
        }
    }

    private var fixture: Fixture {
        if let scenario = Self.scenarioList?.scenarios.first(where: { $0.id == rawValue }) {
            return scenario.library == "ready" ? .library : Fixture(rawValue: scenario.library) ?? .none
        }
        switch self {
        case .choose, .practice, .permission, .permissionGuide,
             .welcome, .welcomeLibrary, .welcomePractice, .welcomeLanded, .welcomeRecording, .welcomeWriting, .welcomeOffice, .welcomeObsidian, .welcomeMoves, .welcomeSettings, .welcomeReady,
             .demoLatex, .demoMarkdown, .demoWord, .demoAi, .demoAiEnd, .demoPicker, .demoTour, .demoPresentation, .demoCheck, .demoShare, .demoOutput, .demoIntro, .demoSlide, .demoFit, .demoWordWays,
             .demoNotes, .demoReveal: return .none
        case .missingLibrary: return .missing
        case .unreadableLibrary: return .unreadable
        case .peekPdf, .peekPdfFind, .homeAdd, .home: return .pdf
        case .homeCheckLibrary: return .checkLibrary
        case .settingsEngineFailure: return .blockedProfile
        default: return .library
        }
    }

    var capturesKeyWindow: Bool {
        settingsPane != nil || showsWelcome || surface == .home
            || (surface == .demo && self != .demoPicker && self != .demoReveal)
    }
    private var capture: Capture { capturesKeyWindow ? .window : .rect }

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
             .settingsSearch, .settingsShortcutConflict: .general
        case .settingsAppearance, .settingsAppearanceLarger, .settingsIncreaseContrast, .settingsRightToLeft: .general
        case .settingsCiting, .settingsObsidian: .citing
        case .settingsShortcuts: .shortcuts
        case .settingsAi: .ai
        case .settingsLibrary, .settingsLibraryLarger: .libraries
        case .settingsUpdates, .settingsUpdatesReady: .general
        case .settingsAbout, .settingsAboutLinks: .about
        default: nil
        }
    }

    /// Writes an invented file into this capture's own settings folder.
    private static func inventedFile(_ name: String, _ text: String) -> URL? {
        guard let folder = ProcessInfo.processInfo.environment["IBIS_CONFIG_DIR"], folder.hasPrefix("/") else {
            FileHandle.standardError.write(Data("Invented files need an isolated settings directory.\n".utf8))
            return nil
        }
        let file = URL(fileURLWithPath: folder).appendingPathComponent(name)
        do { try Data(text.utf8).write(to: file) } catch { return nil }
        return file
    }

    /// An invented online check, kept where the engine reads it: Crossref lists
    /// a retraction of the review library's one DOI, and a web page's link is dead
    /// with an archived copy.
    private static func inventOnlineStatus() -> Bool {
        guard let folder = ProcessInfo.processInfo.environment["IBIS_CONFIG_DIR"], folder.hasPrefix("/") else { return false }
        let now = Int(Date().timeIntervalSince1970)
        let status = """
        {"dois": {"10.5555/invented-harbours": {"retraction_checked": \(now), "retraction": "updates-listed",
          "updates": [{"kind": "retracted", "is_notice": false, "related_doi": "10.5555/invented-notice"}]}},
         "links": {"https://example.org/lighthouse": {"checked": \(now), "status": "dead",
          "snapshot_url": "https://web.archive.org/web/2025/https://example.org/lighthouse"}}}
        """
        // The engine reads the stable profile's settings, or this app's when only it has some.
        for name in ["com.ibiscite.ibis", "com.ibiscite.ibis.native"] {
            let profile = URL(fileURLWithPath: folder).appendingPathComponent(name)
            do {
                try FileManager.default.createDirectory(at: profile, withIntermediateDirectories: true)
                try Data(status.utf8).write(to: profile.appendingPathComponent("online-status.json"))
            } catch { return false }
        }
        return true
    }

    /// Cites the review library, with one key it lacks.
    private static let inventedManuscript = """
    # Field notes

    The invented coast keeps moving [@tidal-notebook, p. 4].

    A later survey reads the tide line as a record [see @tidal-notebook, ch. 2]. One source is not in the library yet [@marsh2024].
    """

    /// A small invented `.bib` with a journal spelled two ways, unprotected capitals and loose keys.
    private static let inventedBib = """
    @article{shore,
      title = {Shorelines in Motion on the North Sea},
      author = {Okafor, Adaeze and Lin, Wei},
      journal = {Journal of Imaginary Coasts},
      year = {2019}
    }

    @article{tides,
      title = {Tide Tables for an Invented Estuary},
      author = {Aster, Juno},
      journal = {J. Imaginary Coasts},
      year = {2026}
    }

    @book{vale2021,
      title = {Reading the tide line},
      author = {Vale, Mira},
      publisher = {Harbour Press},
      year = {2021}
    }
    """

    /// Review uses only invented replies. It never requests vault access.
    private func showIntegrationsForReview() {
        guard self == .welcomeOffice || self == .welcomeObsidian || self == .settingsObsidian else { return }
        let setup = IntegrationButton(action: .setUpWord, before: .stopServer,
                                      label: PickerWords.text(.settingsWordSetUp), progress: nil)
        IntegrationPane.word.showForReview(IntegrationResult(
            button: setup, copies: nil, problem: nil, status: PickerWords.text(.settingsWordNeeded),
            vaults: [], wordServer: nil))
        guard self != .welcomeOffice else { return }
        let folder = "/Users/mira/Documents/"
        let update = IntegrationButton(action: .updateVaults, before: nil,
                                       label: PickerWords.text(.settingsObsidianUpdate), progress: nil)
        let on = IntegrationVault(installed: true, name: "Field Notes", path: folder + "Field Notes",
                                  status: PickerWords.text(.settingsObsidianVaultOn) + "\n" + PickerWords.text(.settingsObsidianReopen),
                                  toggle: .removeVault(path: folder + "Field Notes"), update: nil)
        let off = IntegrationVault(installed: false, name: "Thesis Drafts", path: folder + "Thesis Drafts",
                                   status: PickerWords.text(.settingsObsidianVaultOff),
                                   toggle: .setUpVault(path: folder + "Thesis Drafts"), update: nil)
        let disabled = IntegrationVault(installed: true, name: "Reading Log", path: folder + "Reading Log",
                                        status: PickerWords.text(.settingsObsidianVaultDisabled),
                                        toggle: .removeVault(path: folder + "Reading Log"), update: nil)
        let old = IntegrationVault(installed: true, name: "Lecture Notes", path: folder + "Lecture Notes",
                                   status: PickerWords.text(.settingsObsidianVaultOutdated),
                                   toggle: .removeVault(path: folder + "Lecture Notes"), update: update)
        IntegrationPane.obsidian.showForReview(IntegrationResult(
            button: nil, copies: nil, problem: self == .settingsObsidian ? PickerWords.text(.settingsObsidianFailed) : nil,
            status: "", vaults: self == .settingsObsidian ? [on, old, disabled, off] : [on, off, disabled], wordServer: nil))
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

    func run(panel: PickerPanel, engine: EngineClient, settings: NativeSettingsWindow, welcome: () -> WelcomeWindow,
             demo: () -> DemoWindow?, home: () -> HomeWindow?, status: NSStatusItem) async {
        trace("start")
        // Every shot on the built-in display, at its 2x scale.
        let screen = NSScreen.screens.first { screen in
            (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? CGDirectDisplayID)
                .map { CGDisplayIsBuiltin($0) != 0 } ?? false
        } ?? NSScreen.main
        if self == .menuBar {
            // The status item's own image, colour then monochrome, in a strip of
            // menu bar material in the requested appearance: the person's real
            // menu bar follows their wallpaper, not the review's appearance.
            guard let colour = status.button?.image,
                  let file = Bundle.main.url(forResource: "ibis-menu-bar", withExtension: "png"),
                  let template = NSImage(contentsOf: file) else {
                trace("the menu bar images are missing")
                exit(1)
            }
            template.isTemplate = true
            template.size = colour.size
            let strip = menuBarStrip([colour, template], on: screen)
            backdrop(behind: strip)
            _ = await readyWindows { [strip] }
            if let area = area(of: [strip]) { report(area) }
            return
        }
        if self == .copyReceipt || self == .copyReceiptLong {
            let text = "Copied. Press ⌘V to paste."
            let copied = self == .copyReceipt ? "(Vale, 2024)" :
                "Lindqvist, A. (2018). Reading the tide line. Okafor, A., & Lin, W. (2019). Shorelines in motion: Sediment, memory and the invented coast. Journal of Imaginary Coasts. Vale, M. (2024). Lantern gardens and the rhythm of imaginary cities."
            let receipt = NoticeHUD.shared.showCopy(text, copied: copied, animate: true, on: screen)
            guard screen?.visibleFrame.contains(receipt.frame) == true else {
                trace("the receipt does not fit on screen")
                exit(1)
            }
            backdrop(behind: receipt)
            _ = await readyWindows { receipt.isVisible ? [receipt] : [] }
            // The beaks are marks, not words; Vision can join one to the bracket beside it.
            for mark in NoticeHUD.shared.reviewMarks.values {
                let region = mark.insetBy(dx: -DesignTokens.gapGroup, dy: -DesignTokens.gapRelated)
                reportContrastRegion("symbol", region, in: receipt, capture: captureFrame(of: [receipt]))
            }
            if let area = area(of: [receipt]) { report(area) }
            return
        }
        if surface == .demo {
            await runDemo(demo(), on: screen)
            return
        }
        if surface == .home, let controller = home(), let window = controller.window {
            if let area = screen?.visibleFrame {
                window.setFrameOrigin(NSPoint(x: area.midX - window.frame.width / 2,
                                              y: area.midY - window.frame.height / 2))
            }
            await readyKeyWindow(window)
            let store = controller.store
            await waitFor("the Ibis window to load") {
                if let problem = store.messages[store.section], store.model == nil {
                    trace(problem)
                    exit(1)
                }
                return store.model != nil
            }
            if self == .homeAdd {
                store.openAddReference("@book{invented2026, title={Notes from an Imaginary Estuary}, author={Lee, Ada}, year={2026}}")
                await waitFor("the selected library") { store.referenceTarget != nil }
                await waitFor("the Add Reference sheet") {
                    window.attachedSheet?.isVisible == true && store.reviewSheet[.systemButton] != nil
                }
                if let sheet = window.attachedSheet {
                    _ = await readyWindows { [sheet] }
                    reportSheetRegions(sheet, parent: window, store: store)
                    report("\(sheet.windowNumber)")
                }
                return
            }
            if self == .homeShare || self == .homeShareDraft {
                if self == .homeShareDraft {
                    guard let draft = try? await store.searchReferences("shore"), !draft.isEmpty else { exit(1) }
                    store.setDraft(draft.map(\.item))
                }
                store.sharing = true
                await waitFor("the Share sheet and draft summary") {
                    window.attachedSheet?.isVisible == true && !store.busy
                        && (self == .homeShareDraft ? store.packSummary != nil : store.messages[.share] != nil)
                }
                if let sheet = window.attachedSheet {
                    _ = await readyWindows { [sheet] }
                    report("\(sheet.windowNumber)")
                }
                return
            }
            if self == .homeReviewChanges || self == .homeCheckLibrary {
                if self == .homeCheckLibrary {
                    var checkLibrary: (() -> Void)?
                    store.didShowAction = { action, perform in
                        if case .checkLibrary = action.target { checkLibrary = perform }
                    }
                    defer { store.didShowAction = nil }
                    store.select(.cited)
                    await waitFor("Check Library in Cited") { checkLibrary != nil && !store.busy }
                    checkLibrary?()
                    await waitFor("the library report") {
                        store.reports[.cited]?.findings.contains { $0.text.contains("not-a-doi") } == true
                            && !store.busy && store.inlineReview() != nil
                    }
                    _ = await readyWindows { [window] }
                    reportSidebarRegions(store.reviewSidebar, in: window)
                    reportFieldRegions(in: window, capture: window.frame)
                    report("\(window.windowNumber)")
                    return
                } else {
                    guard let file = Self.inventedFile("Field Notes.bib", Self.inventedBib) else { exit(1) }
                    store.preview { .fix(apply: $0, capitals: true, documents: nil, files: nil, journals: true, keys: .authorYear,
                                         path: file.path, pdfs: nil, set: nil, sort: true) }
                }
                await waitFor("the Review Changes sheet") {
                    window.attachedSheet?.isVisible == true && store.reviewSheet[.systemButton] != nil
                }
                if let sheet = window.attachedSheet {
                    _ = await readyWindows { [sheet] }
                    reportSheetRegions(sheet, parent: window, store: store)
                    report("\(sheet.windowNumber)")
                }
                return
            }
            if self == .homeBibliography {
                do { try await recordReviewCitation(using: engine.separateConnection(), file: panel.store.file) }
                catch { trace("Could not prepare the invented citation: \(pickerError(error))"); exit(1) }
                store.showCited(sinceOpening: false)
                await waitFor("the cited references and their bibliography") {
                    !store.citedReferences.isEmpty && !store.busy && store.bibliography != nil
                }
            } else {
                guard let file = Self.inventedFile("Field Notes.md", Self.inventedManuscript) else { exit(1) }
                store.open(file)
                await waitFor("the checked document and its bibliography", timeout: .seconds(30), detail: {
                    let report = store.reports[.thisDocument]
                    return " (section \(store.section), report \(report != nil), citations "
                        + "\(report?.citations?.map(\.items.count) ?? []), busy \(store.busy), "
                        + "message \(store.messages[.thisDocument] ?? "none"))"
                }) {
                    store.reports[.thisDocument] != nil && !store.busy && store.bibliography != nil
                }
            }
            await waitFor("the sidebar selection") { store.reviewSidebar[.systemSelection] != nil }
            reportSidebarRegions(store.reviewSidebar, in: window)
            reportSubtitleRegion(in: window)
            reportFieldRegions(in: window, capture: window.frame)
            report("\(window.windowNumber)")
            return
        }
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
                let area = shown.insetBy(dx: -DesignTokens.gapPage, dy: -DesignTokens.gapPage)
                report("rect \(Int(area.minX)),\(Int(area.minY)),\(Int(area.width)),\(Int(area.height))")
            }
            return
        }
        showIntegrationsForReview()
        if showsWelcome {
            let welcome = welcome()
            welcome.showWindow(nil)
            if self == .welcomeLibrary { welcome.selectSampleForReview() }
            if self == .welcomePractice || self == .welcomeRecording { welcome.showStepForReview(.practice) }
            if self == .welcomeLanded { welcome.showLandedForReview() }
            if self == .welcomeWriting || self == .welcomeOffice || self == .welcomeObsidian {
                welcome.chooseWritingForReview(integrations: self != .welcomeWriting)
            }
            if self == .welcomeMoves { welcome.showStepForReview(.moves) }
            if self == .welcomeSettings { welcome.showStepForReview(.settings) }
            if self == .welcomeReady { welcome.showStepForReview(.ready) }
            guard let window = welcome.window else { return }
            if let area = screen?.visibleFrame {
                window.setFrameOrigin(NSPoint(x: area.midX - window.frame.width / 2,
                                              y: area.midY - window.frame.height / 2))
            }
            await waitFor("the Welcome window to load", timeout: .seconds(30)) { welcome.loadForReview() }
            if self == .welcomeLibrary || self == .welcomeWriting {
                await waitFor("the chosen rows to lay out") { welcome.reviewAnchors[.welcomeSelection] != nil }
            }
            await readyKeyWindow(window)
            if self == .welcomeRecording { welcome.recordShortcut() }
            if let button = welcome.reviewAnchors[.systemButton] {
                reportContrastRegion("default-button", button, in: window, capture: window.frame)
            }
            if let check = welcome.reviewAnchors[.welcomeSelection] {
                reportContrastRegion("symbol", check.insetBy(dx: -DesignTokens.gapTight, dy: -DesignTokens.gapTight), in: window, capture: window.frame)
            }
            // An app's own icon is a picture, not words, whatever letters it draws.
            if let icon = welcome.reviewAnchors[.welcomeAppIcon] {
                reportContrastRegion("symbol", icon.insetBy(dx: -DesignTokens.gapTight, dy: -DesignTokens.gapTight),
                                     in: window, capture: window.frame)
            }
            reportFieldRegions(in: window, capture: window.frame)
            report("\(window.windowNumber)")
            return
        }
        if let settingsPane {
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
                settings.searchForReview("paste")
                await waitFor("the Paste search result") { settings.reviewMatches.contains { $0.id == .paste } }
                settings.revealForReview(.paste)
                await waitFor("the highlighted Paste row in Citing") {
                    window.title == SettingsPane.citing.title && settings.reviewSidebar[.measure("settings-search-reveal")] != nil
                }
            }
            if self == .settingsAboutLinks {
                settings.showAboutLinksForReview()
                await waitFor("the Links detail and Back button") {
                    window.title != settingsPane.title && window.toolbar?.visibleItems?.isEmpty == false
                }
            }
            await readyKeyWindow(window)
            if self == .settingsShortcutConflict {
                await showShortcutConflict(settings, in: window)
                await readyKeyWindow(window)
            }
            if self == .settingsObsidian {
                // Obsidian sits low on the pane: page down until its first and last vaults are in view.
                await scrollSettings(window, untilVisible: { settings.reviewSidebar })
                await readyKeyWindow(window)
            }
            reportSidebarRegions(settings.reviewSidebar, in: window)
            report("\(window.windowNumber)")
            return
        }
        let store = panel.store
        let scenarioID = switch self {
        case .citationDetails, .chosenOne, .chosenNoMatches, .chosenReduceTransparency: "chosen"
        default: rawValue
        }
        let scenario = Self.scenarioList?.scenarios.first { $0.id == scenarioID }
        // An invented app to paste into, never the one in front.
        let id = self == .copyReason ? "com.apple.Preview" : "com.apple.TextEdit"
        let name = self == .copyReason ? "Preview" : "TextEdit"
        let decision = switch self {
        case .copyReason: IbisCopyOnly
        case .refusedPaste: IbisSecureField
        default: IbisPasted
        }
        store.pinnedDestination = (name, decision)
        panel.pinned = (id, name, screen)
        // Keep the captured panel open if another app becomes active.
        panel.choosingLibrary = true
        panel.summon()
        backdrop(behind: panel)
        await settle(store)
        // The same format in every shot, whichever app is in front.
        if store.libraryReady { store.useFormatOnce(Self.scenarioList?.format ?? "apa") }
        // Any picker state at another text size, so a gallery can cover all three.
        if let size = ProcessInfo.processInfo.environment["IBIS_REVIEW_TEXT_SIZE"].flatMap(TextSize.init(rawValue:)) {
            store.changeSize(size == .smaller ? -2 : size == .larger ? 2 : 0)
            await waitFor("the review text size") { store.textSize == size }
            await settle(store)
        }
        if display == .differentiate, !NSWorkspace.shared.accessibilityDisplayShouldDifferentiateWithoutColor {
            trace("Differentiate Without Colour is off")
            exit(1)
        }
        if display == .reduceTransparency, !NSWorkspace.shared.accessibilityDisplayShouldReduceTransparency {
            trace("Reduce Transparency is off")
            exit(1)
        }
        switch self {
        case .empty:
            await settle(store)
            await checkContentSizing(panel, search: Self.scenarioList?.scenarios.first { $0.id == "results" }?.query ?? "invented")
        case .results, .resultsRightToLeft: store.type(scenario?.query ?? "invented")
        case .resultsOne: store.type("clockmaker")
        case .resultsMany: store.type("the")
        case .resultsLongTitle: store.type("cartographies")
        case .referenceAddition:
            guard let directory = ProcessInfo.processInfo.environment["IBIS_CONFIG_DIR"] else { exit(1) }
            let file = URL(fileURLWithPath: directory).appendingPathComponent("Invented References.bib")
            do { try Data().write(to: file) } catch { exit(1) }
            store.send(.lookupText(text: """
                @book{invented, title={The Lanternmaker's Atlas}, author={Vale, Ada},
                      year={2026}, publisher={Invented Press}, isbn={9780000000422}}
                """))
            await settle(store)
            store.run(.enableOnlineLookup)
            await settle(store)
            store.send(.lookupBibtex(path: file.path))
            await settle(store)
            guard store.screen?.addition?.review != nil else { exit(1) }
        case .chosen, .citationDetails, .chosenOne, .chosenNoMatches, .chosenReduceTransparency:
            let queries = (scenario?.add ?? []).prefix(self == .chosenOne ? 1 : .max)
            for query in queries {
                store.type(query)
                await settle(store)
                store.add()
                await settle(store)
            }
            store.clearSearch()
            await settle(store)
            guard !queries.isEmpty, store.added.count == queries.count else { exit(1) }
            if self == .citationDetails { store.openCitationDetails() }
            if self == .chosenNoMatches {
                store.type("zzqxv")
                await settle(store)
                guard store.screen?.empty?.kind == .noMatches, store.screen?.preview != nil else { exit(1) }
            }
        case .formatPopover:
            store.type(scenario?.query ?? "shore")
            await settle(store)
            let frame = panel.frame
            store.openFormatMenu()
            store.formatQuery = scenario?.formatQuery ?? "chicago"
            await waitFor("inline format results and both previews at the same top edge") {
                store.formatMode?.preview?.citation != nil && store.formatMode?.preview?.entry != nil
                    && abs(panel.frame.maxY - frame.maxY) <= 1 && panel.frame.width == frame.width
            }
        case .palette:
            store.type(scenario?.query ?? "shore")
            await settle(store)
            store.searchInput("> \(scenario?.actionQuery ?? "open")")
            await settle(store)
            guard store.inPalette, !store.showsFooter else { exit(1) }
            panel.focusSearch()
        case .citationVerification, .citationVerificationFixed:
            guard let actions = try? MacSystemActions.running() else { exit(1) }
            let text = "See (Iwata, 2016) and (Miro, 2024).\nVale, M. (2020). Reading the tide line."
            let verification = CitationVerification(text: text, file: store.file?.path, actions: actions)
            panel.showCitationVerification(verification)
            await waitFor("citation verification rows") {
                verification.review?.rows.count == 3
            }
            if self == .citationVerificationFixed {
                guard let index = verification.review?.rows.firstIndex(where: { !$0.fix.isEmpty }) else { exit(1) }
                verification.fix(index)
            }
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
            await waitFor("search results to lay out") { store.showsList && resultsFit(panel) && expectedFrame(panel) }
            let priorFrame = panel.frame
            store.type(queries[1])
            await settle(store)
            await waitFor("a compact no matches view at the same top edge") {
                store.screen?.empty?.kind == .noMatches && panel.frame.height < priorFrame.height
                    && abs(panel.frame.maxY - priorFrame.maxY) <= 1 && store.anchors[.delivery] == nil
            }
        case .practice:
            store.startReviewPractice()
            await settle(store)
            store.type("shannon")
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
                store.changeDetails(first.target, to: first.details.with(locator: Locator(term: .page, value: "417")))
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
                store.edit(first.target)
            }
        case .peek:
            store.type(scenario?.query ?? "shore")
            await settle(store)
            store.togglePeek()
            await waitFor("the rendered Peek window") {
                guard let row = store.peekRow, let rendered = store.renderedPeek else { return false }
                return NSApp.windows.contains {
                    $0 is PeekPanel && $0.isVisible && $0.accessibilityLabel() == "\(row.title), \(rendered.heading)"
                }
            }
        case .peekPdf, .peekPdfFind:
            let query = "tidal notebook"
            store.type(query)
            await settle(store)
            let top = panel.frame.maxY
            store.run(.peek)
            await waitFor("the local PDF in Peek", timeout: .seconds(20)) { panel.peekHasPDF }
            guard let window = NSApp.windows.first(where: { $0 is PeekPanel && $0.isVisible }) as? PeekPanel,
                  let reader = window.reader else { exit(1) }
            // The title is on every page, so the search's first match after page 1 may open page 2.
            await waitFor("keyboard focus on the PDF once the opening search settles") {
                window.isKeyWindow && reader.pageViewReady && !reader.openingFind && reader.pageIndex <= 1
            }
            for (arrow, code) in [("\u{f700}", UInt16(126)), ("\u{f701}", UInt16(125))] {
                guard let key = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                                 windowNumber: window.windowNumber, context: nil, characters: arrow,
                                                 charactersIgnoringModifiers: arrow, isARepeat: false, keyCode: code) else { exit(1) }
                window.sendEvent(key)
            }
            await waitFor("the displayed PDF page, its printed locator and steady search") {
                guard let page = reader.pageView?.currentPage else { return false }
                return reader.document.index(for: page) == 1 && store.settled
                    && store.citation.first?.details.locator?.value == "42"
                    && store.query == query && abs(panel.frame.maxY - top) <= 1
            }
            guard let selection = reader.document.findString("Each tide rewrote the edge of the harbour.", withOptions: []).first else { exit(1) }
            reader.pageView?.setCurrentSelection(selection, animate: false)
            await waitFor("the selected quotation") { reader.canQuote }
            if self == .peekPdfFind {
                reader.openFind()
                reader.searchPDF("harbour")
                await waitFor("PDFKit search matches") { !reader.matches.isEmpty && reader.matchIndex != nil }
            }
        case .scopeSuggestions:
            store.type("lib:")
            await waitFor("library scope completions") { store.settled && !store.scopeSuggestions.isEmpty }
        case .flaggedRow, .flaggedRowDifferentiate:
            guard Self.inventOnlineStatus() else { exit(1) }
            store.type("light")
            await settle(store)
            guard let row = store.rows.first(where: { $0.flag?.kind == .retraction }) else {
                trace("no flagged row")
                exit(1)
            }
            store.highlight(row.id)
            await waitFor("the flag card") { store.flaggedRow?.id == row.id }
        case .keyHints, .keyHelp:
            store.type("invented")
            await settle(store)
            if self == .keyHints { store.showNumbers(true) }
            else { store.run(.keyboardHelp) }
        default: break
        }
        await settle(store)
        await waitFor("picker layout") { resultsFit(panel) }
        if scenario != nil {
            await waitFor("the picker fitting its content") { expectedFrame(panel) }
        }
        if self == .reloading {
            await waitFor("focused footer") {
                panel.keyboardFocus?.wrappedValue = .format
                return panel.keyboardFocus?.wrappedValue == .format && store.searchField?.hasFocus == false
            }
            let height = panel.frame.height
            store.reload()
            await waitFor("the reloading footer") {
                store.isReloading && store.anchors[.measure("reloadProgress")] != nil && store.anchors[.delivery] != nil
                    && panel.keyboardFocus?.wrappedValue == nil && store.searchField?.hasFocus == true
                    && panel.frame.height == height
            }
        }
        if self == .larger, store.resultsLayout.maximumOffset > 0, !(await checkArrowReveal(panel)) { exit(1) }
        if self == .refusedPaste, store.engineNotice?.kind != .copy {
            trace("paste refusal notice missing")
            return
        }
        let windows = await readyWindows {
            let windows = NSApp.windows.filter {
                $0 !== Self.backdropWindow && $0.isVisible && ($0.level >= .floating || $0.className.contains("Popover"))
                    && !$0.className.contains("StatusBar")
            }
            guard windows.contains(panel) else { return [] }
            if self == .palette, !store.isKey || store.searchField?.hasFocus != true {
                panel.focusSearch()
                return []
            }
            if [.peek, .peekPdf, .peekPdfFind].contains(self),
               !windows.contains(where: { $0 is PeekPanel }) { return [] }
            if self == .keyHelp, store.anchors[.emptyBody] == nil { return [] }
            if self == .details || self == .citationDetails {
                guard store.citationDetailsOpen, store.anchors[.citation] != nil, expectedFrame(panel) else { return [] }
                // The detail fields settle their heights a moment after opening; take the shot once the panel stops growing.
                let polls = Self.detailsFrame?.frame == panel.frame ? (Self.detailsFrame?.polls ?? 0) + 1 : 0
                Self.detailsFrame = (panel.frame, polls)
                if polls < 10 { return [] }
            }
            return windows
        }
        guard columnsLineUp(store) else { exit(1) }
        reportGeometry(rawValue, panel: panel)
        let frame = captureFrame(of: windows)
        var measured = store.anchors
        if let field = store.searchField, let query = measured[.query], let start = queryStart(field) {
            measured[.measure("queryText")] = CGRect(x: start, y: query.minY, width: 1, height: query.height)
        }
        reportAnchors(measured, in: panel, capture: frame)
        for case let peek as PeekPanel in windows { reportAnchors(peek.reviewAnchors, in: peek, capture: frame, prefix: "peek.") }
        reportPickerRegions(store, in: panel, capture: frame)
        for window in windows {
            if let reader = window as? PeekPanel, let button = reader.reviewAnchors[.systemButton] {
                reportContrastRegion("default-button", button, in: reader, capture: frame)
            }
            if let peek = window as? PeekPanel {
                for case let (.sidebarIcon, beak) in peek.reviewAnchors {
                    let mark = beak.insetBy(dx: -DesignTokens.gapTight, dy: -DesignTokens.gapTight)
                    reportContrastRegion("symbol", mark, in: peek, capture: frame)
                }
            }
            reportFieldRegions(in: window, capture: frame)
        }
        report(area(frame))
    }

    /// Seed the isolated review profile with a confirmed delivery, without writing a clipboard.
    private func recordReviewCitation(using engine: EngineClient, file: URL?) async throws {
        _ = try await engine.open(PickerOpenRequest(app: "com.apple.TextEdit", appRun: nil, editor: nil, file: file?.path,
            historyDocument: nil, identity: nil, language: .enUS, presentation: nil,
            reload: nil, resume: nil, rowsFirst: nil, site: nil, summoned: nil))
        let state = try await engine.act(.type(query: "lantern gardens"))
        guard let preview = state.screen.preview else { throw CocoaError(.fileReadCorruptFile) }
        _ = try await engine.deliver(PickerDeliverRequest(contentHash: preview.contentHash,
            delivery: UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased(), intent: .copy,
            ticket: preview.ticket)) { _ in 42 }
    }

    /// An invented shoreline behind the picker, so a shot shows the glass over
    /// the same picture every time and never what is on the person's screen.
    private func backdrop(behind panel: NSWindow) {
        guard let screen = panel.screen ?? NSScreen.main else { return }
        let window = NSWindow(contentRect: screen.frame, styleMask: [.borderless], backing: .buffered, defer: false)
        // Keep other floating panels out of the composited review rectangle.
        let cover = NSWindow.Level(rawValue: NSWindow.Level.screenSaver.rawValue - 2)
        window.level = cover
        if panel.level <= cover { panel.level = .init(rawValue: cover.rawValue + 1) }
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
    private static var detailsFrame: (frame: CGRect, polls: Int)?
    private static var menuBarStrip: NSWindow?

    private func menuBarStrip(_ images: [NSImage], on screen: NSScreen?) -> NSWindow {
        let height = NSStatusBar.system.thickness
        let views = images.map { image in
            let view = NSImageView(image: image)
            view.imageScaling = .scaleNone
            return view
        }
        let stack = NSStackView(views: views)
        stack.spacing = DesignTokens.gapGroup
        stack.edgeInsets = NSEdgeInsets(top: 0, left: DesignTokens.gapSection, bottom: 0, right: DesignTokens.gapSection)
        let bar = NSVisualEffectView()
        bar.material = .menu
        bar.blendingMode = .behindWindow
        bar.state = .active
        stack.translatesAutoresizingMaskIntoConstraints = false
        bar.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.leadingAnchor.constraint(equalTo: bar.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: bar.trailingAnchor),
            stack.centerYAnchor.constraint(equalTo: bar.centerYAnchor),
            bar.heightAnchor.constraint(equalToConstant: height),
        ])
        let window = NSWindow(contentRect: .zero, styleMask: [.borderless], backing: .buffered, defer: false)
        window.appearance = NSApp.appearance
        window.isOpaque = false
        window.backgroundColor = .clear
        window.contentView = bar
        window.setContentSize(bar.fittingSize)
        if let frame = screen?.visibleFrame {
            window.setFrameOrigin(NSPoint(x: frame.midX - window.frame.width / 2, y: frame.midY))
        }
        window.orderFront(nil)
        Self.menuBarStrip = window
        return window
    }
    /// The margin a rect shot keeps around what it shows.
    private static let capturePadding = DesignTokens.gapPage
    private static var guide: PermissionGuide?

    /// The windows' union in screen points from the top left, as `screencapture -R` takes it.
    private func area(of windows: [NSWindow]) -> String? {
        guard !windows.isEmpty else { return nil }
        return area(captureFrame(of: windows))
    }

    private func captureFrame(of windows: [NSWindow]) -> CGRect {
        let frame = windows.map(\.frame).reduce(CGRect.null) { $0.union($1) }
            .insetBy(dx: -Self.capturePadding, dy: -Self.capturePadding)
        guard let display = (Self.backdropWindow?.screen ?? windows.first?.screen)?.visibleFrame else { return frame }
        return frame.intersection(display)
    }

    private func area(_ frame: CGRect) -> String {
        let top = NSScreen.screens.first?.frame.maxY ?? frame.maxY
        return "rect \(Int(frame.minX)),\(Int(top - frame.maxY)),\(Int(frame.width)),\(Int(frame.height))"
    }

    /// Every laid-out part in capture points from the top left, for an alignment
    /// measure over the pictures. Only with `IBIS_REVIEW_ANCHORS=1`.
    private func reportAnchors(_ anchors: [PickerStore.Anchor: CGRect], in window: NSWindow, capture: CGRect,
                               prefix: String = "") {
        guard ProcessInfo.processInfo.environment["IBIS_REVIEW_ANCHORS"] == "1" else { return }
        let dark = window.effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
        var lines = ""
        for (anchor, rect) in anchors where !rect.isEmpty {
            let x = window.frame.minX + rect.minX - capture.minX
            let y = capture.maxY - (window.frame.maxY - rect.minY)
            let name = prefix + String(describing: anchor).replacingOccurrences(of: "\t", with: " ")
            lines += String(format: "columns anchor\t%@\t%@\t%@\t%.2f\t%.2f\t%.2f\t%.2f\n", rawValue,
                            dark ? "dark" : "light", name, x, y, rect.width, rect.height)
        }
        FileHandle.standardError.write(Data(lines.utf8))
    }

    /// OCR uses a normalized rectangle measured from the image's bottom left.
    private func reportContrastRegion(_ role: String, _ frame: CGRect, in window: NSWindow, capture: CGRect) {
        guard !frame.isEmpty else { return }
        let bounds = [(window.frame.minX + frame.minX - capture.minX) / capture.width,
                      (window.frame.maxY - frame.maxY - capture.minY) / capture.height,
                      frame.width / capture.width, frame.height / capture.height]
        print("contrast-region " + ([role] + bounds.map { String(Double($0)) }).joined(separator: ","))
    }

    private func reportSidebarRegions(_ anchors: [PickerStore.Anchor: CGRect], in window: NSWindow) {
        for (anchor, region) in anchors {
            switch anchor {
            case .systemSelection: reportContrastRegion("sidebar-selection", region, in: window, capture: window.frame)
            case .sidebarIcon: reportContrastRegion("symbol", region, in: window, capture: window.frame)
            default: break
            }
        }
    }

    /// The window subtitle, which macOS draws in its own secondary ink.
    /// The picker's native buttons and symbols, which the contrast check judges by their own rules.
    private func reportPickerRegions(_ store: PickerStore, in panel: NSWindow, capture frame: CGRect) {
        for (anchor, region) in store.anchors {
            switch anchor {
            case .systemButton, .additionSave: reportContrastRegion("default-button", region, in: panel, capture: frame)
            case .format, .actions, .delivery, .noticeAction, .recoveryAction:
                reportContrastRegion("glass-button", region, in: panel, capture: frame)
            case .addedMark, .referenceActions, .flagMark:
                reportContrastRegion("symbol", region, in: panel, capture: frame)
            case .citationDisclosure, .formatDisclosure:
                reportContrastRegion("symbol", region.insetBy(dx: -2, dy: -2), in: panel, capture: frame)
            case .citationQuote:
                // Vision's box can extend into the padding around the beak.
                let mark = region.insetBy(dx: -DesignTokens.gapTight, dy: -DesignTokens.gapTight)
                reportContrastRegion("symbol", mark, in: panel, capture: frame)
            default: break
            }
        }
    }

    private func reportSubtitleRegion(in window: NSWindow, capture: CGRect? = nil) {
        guard !window.subtitle.isEmpty, let frame = window.contentView?.superview else { return }
        func find(_ view: NSView) -> NSTextField? {
            if let field = view as? NSTextField, field.stringValue == window.subtitle { return field }
            return view.subviews.lazy.compactMap(find).first
        }
        guard let field = find(frame) else {
            trace("window subtitle not found")
            return
        }
        let rect = field.convert(field.bounds, to: nil)
        reportContrastRegion("window-subtitle", CGRect(x: rect.minX, y: window.frame.height - rect.maxY,
                                                       width: rect.width, height: rect.height),
                             in: window, capture: capture ?? window.frame)
    }

    /// WindowServer includes the dimmed parent in a native sheet capture.
    private func reportSheetRegions(_ sheet: NSWindow, parent: NSWindow, store: HomeStore) {
        let capture = parent.frame
        let frame = sheet.frame
        let local = CGRect(x: frame.minX - capture.minX, y: capture.maxY - frame.maxY,
                           width: frame.width, height: frame.height)
        reportContrastRegion("active-sheet", local, in: parent, capture: capture)
        if let button = store.reviewSheet[.systemButton] {
            reportContrastRegion("default-button", button, in: sheet, capture: capture)
        }
    }

    /// Measure only the native magnifier and fields showing their system prompt.
    private func reportFieldRegions(in window: NSWindow, capture: CGRect) {
        func record(_ role: String, _ rect: CGRect, of field: NSTextField) {
            let rect = field.convert(rect, to: nil)
            let region = CGRect(x: rect.minX, y: window.frame.height - rect.maxY, width: rect.width, height: rect.height)
            reportContrastRegion(role, region, in: window, capture: capture)
        }

        func walk(_ view: NSView) {
            guard !view.isHidden else { return }
            if let field = view as? NSTextField {
                if let cell = field.cell as? NSSearchFieldCell, cell.searchButtonCell != nil {
                    record("symbol", cell.searchButtonRect(forBounds: field.bounds), of: field)
                }
                if field.stringValue.isEmpty,
                   field.placeholderString?.isEmpty == false || (field.placeholderAttributedString?.length ?? 0) > 0 {
                    record("placeholder", field.bounds, of: field)
                }
            }
            view.subviews.forEach(walk)
        }
        if let content = window.contentView { walk(content) }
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

    /// Scrolls the pane's form down a third at a time until the Obsidian section's
    /// first and last rows lie inside the window, with room for its header and footer.
    private func scrollSettings(_ window: NSWindow, untilVisible anchors: () -> [PickerStore.Anchor: CGRect]) async {
        func scrollViews(_ view: NSView) -> [NSScrollView] {
            if let scroll = view as? NSScrollView { return [scroll] }
            return view.subviews.flatMap(scrollViews)
        }
        guard let content = window.contentView,
              let form = scrollViews(content).max(by: { ($0.documentView?.frame.height ?? 0) < ($1.documentView?.frame.height ?? 0) })
        else { trace("no Settings form to scroll"); exit(1) }
        // SwiftUI's global frames run down from the content's top, under the toolbar.
        let height = content.bounds.height
        let top = height - window.contentLayoutRect.height
        let margin = MacLayout.settingsRowHeight
        for _ in 0..<30 {
            let found = anchors()
            let clip = form.contentView
            var origin = clip.bounds.origin
            if let first = found[.measure("obsidian-first")], let last = found[.measure("obsidian-last")] {
                if first.minY >= top + margin, last.maxY <= height - margin { return }
                // Laid out: put the header just under the toolbar.
                origin.y += first.minY - (top + margin * 2)
            } else {
                origin.y += clip.bounds.height / 3
            }
            clip.scroll(to: origin)
            form.reflectScrolledClipView(clip)
            try? await Task.sleep(for: .milliseconds(150))
        }
        trace("timeout waiting for the Obsidian section in view")
        exit(1)
    }

    private func waitFor(_ step: String, timeout: Duration = .seconds(15),
                         detail: () -> String = { "" }, _ condition: () -> Bool) async {
        let clock = ContinuousClock()
        let deadline = clock.now + timeout
        repeat {
            if condition() { return }
            try? await Task.sleep(for: .milliseconds(25))
        } while clock.now < deadline
        trace("timeout waiting for \(step)\(detail())")
        exit(1)
    }

    private func readyKeyWindow(_ window: NSWindow) async {
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        _ = await readyWindows { NSApp.isActive && window.isKeyWindow ? [window] : [] }
    }

    private func showShortcutConflict(_ settings: NativeSettingsWindow, in window: NSWindow) async {
        let other = HotKey {}
        defer { withExtendedLifetime(other) {} }
        guard let shortcut = try? OpeningShortcut.parse("Control+Alt+Shift+Command+F18"),
              other.register(shortcut),
              let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: shortcut.modifiers, timestamp: 0,
                windowNumber: window.windowNumber, context: nil, characters: shortcut.menuKey,
                charactersIgnoringModifiers: shortcut.menuKey, isARepeat: false, keyCode: UInt16(kVK_F18)
              ),
              settings.recordShortcutForReview(event) else {
            trace("could not reproduce the shortcut conflict")
            exit(1)
        }
        await waitFor("the shortcut conflict warning") {
            settings.reviewSidebar[.measure("settings-shortcut-warning")] != nil
        }
    }

    /// Wait for layout and for the WindowServer to show the same opaque,
    /// positioned windows on successive samples. Glass needs its backdrop too.
    private func readyWindows(_ select: () -> [NSWindow]) async -> [NSWindow] {
        var ready: [NSWindow] = []
        var previous: [Int: CGRect] = [:]
        var waiting = ""
        await waitFor("visible review windows", detail: { waiting }) {
            let windows = select()
            guard !windows.isEmpty else { waiting = " (review window missing)"; return false }
            var visible = windows
            if let backdrop = Self.backdropWindow {
                visible.append(backdrop)
                for window in windows where window.level <= backdrop.level {
                    window.level = .init(rawValue: backdrop.level.rawValue + 1)
                }
            }
            for window in visible {
                window.contentView?.layoutSubtreeIfNeeded()
                window.displayIfNeeded()
            }
            CATransaction.flush()
            let onScreen = CGWindowListCopyWindowInfo(.optionOnScreenOnly, kCGNullWindowID) as? [[String: Any]]
            let ids = Set(visible.map(\.windowNumber))
            if let backdrop = Self.backdropWindow, !windows.isEmpty {
                let frame = captureFrame(of: windows)
                let screenTop = NSScreen.screens.first?.frame.maxY ?? frame.maxY
                let region = CGRect(x: frame.minX, y: screenTop - frame.maxY, width: frame.width, height: frame.height)
                let inFront = (onScreen ?? []).prefix { ($0[kCGWindowNumber as String] as? Int) != backdrop.windowNumber }
                let overlap = inFront.first(where: { entry in
                    guard let id = entry[kCGWindowNumber as String] as? Int, !ids.contains(id),
                          (entry[kCGWindowLayer as String] as? Int) != Int(CGWindowLevelForKey(.cursorWindow)),
                          (entry[kCGWindowOwnerPID as String] as? Int32) != ProcessInfo.processInfo.processIdentifier,
                          (entry[kCGWindowAlpha as String] as? Double ?? 0) > 0,
                          let bounds = entry[kCGWindowBounds as String] as? NSDictionary,
                          let other = CGRect(dictionaryRepresentation: bounds)
                    else { return false }
                    return region.intersects(other)
                })
                if let overlap {
                    let layer = overlap[kCGWindowLayer as String] as? Int ?? backdrop.level.rawValue
                    waiting = " (another window at level \(layer) overlaps the review area)"
                    return false
                }
            }
            var frames: [Int: CGRect] = [:]
            for entry in onScreen ?? [] {
                guard let id = entry[kCGWindowNumber as String] as? Int, ids.contains(id),
                      let alpha = entry[kCGWindowAlpha as String] as? Double, alpha >= 0.99,
                      let bounds = entry[kCGWindowBounds as String] as? NSDictionary,
                      let frame = CGRect(dictionaryRepresentation: bounds), !frame.isEmpty else { continue }
                frames[id] = frame
            }
            defer { previous = frames }
            guard frames.count == visible.count, frames == previous else {
                waiting = " (\(frames.count) of \(visible.count) frames have settled)"
                return false
            }
            ready = windows
            return true
        }
        return ready
    }

    private func expectedFrame(_ panel: PickerPanel) -> Bool {
        let store = panel.store
        let height = max(MacLayout.initialHeight, ceil(store.contentHeight))
        return abs(panel.frame.width - CGFloat(LayoutTokens.pickerMacWidth)) <= 1
            && abs(panel.frame.height - height) <= 1 && panel.frame.height <= store.heightLimit + 1
    }

    private func checkContentSizing(_ panel: PickerPanel, search: String) async {
        let store = panel.store
        await waitFor("the fresh picker size") {
            expectedFrame(panel) && store.anchors[.query] != nil && store.anchors[.emptyBody] != nil
        }
        let openingFrame = panel.frame
        let queryOrigin = store.anchors[.query]?.origin
        func searchStayedInPlace() -> Bool {
            guard let queryOrigin, let origin = store.anchors[.query]?.origin else { return false }
            return abs(origin.x - queryOrigin.x) <= 0.5 && abs(origin.y - queryOrigin.y) <= 0.5
                && abs(panel.frame.maxY - openingFrame.maxY) <= 1
        }
        reportGeometry("opening", panel: panel)
        for (query, count) in [("clockmaker", 1), (search, 3), ("the", 9), ("zzqxv", 0)] {
            store.type(query)
            reportGeometry("typing-\(query)", panel: panel)
            await settle(store)
            await waitFor("\(count) results below the stationary search field") {
                store.rows.count == count && resultsFit(panel) && expectedFrame(panel) && searchStayedInPlace()
            }
            reportGeometry(query, panel: panel)
        }
        store.startOver()
        await settle(store)
        await waitFor("the empty search to fit after Start Over") {
            expectedFrame(panel) && store.query.isEmpty && store.anchors[.emptyBody] != nil && searchStayedInPlace()
        }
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
        if store.citationVerification != nil { return store.anchors[.emptyBody] != nil && expectedFrame(panel) }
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
        if let format = anchors[.format], let actions = anchors[.actions], let delivery = anchors[.delivery] {
            let message = String(format: "columns %@ footer heights=%.1f/%.1f/%.1f centres=%.1f/%.1f/%.1f\n",
                                 rawValue, format.height, actions.height, delivery.height,
                                 format.midY, actions.midY, delivery.midY)
            FileHandle.standardError.write(Data(message.utf8))
            guard [actions, delivery].allSatisfy({ abs($0.height - format.height) <= 0.5
                && abs($0.midY - format.midY) <= 0.5 }) else { return false }
        }
        guard let icon = anchors[.rowIcon], let title = anchors[.rowTitle], anchors[.query] != nil,
              let field = store.searchField else { return true }
        let rightToLeft = field.userInterfaceLayoutDirection == .rightToLeft
        guard display != .rightToLeft || (rightToLeft && field.alignment == .right) else { return false }
        func leading(_ rect: CGRect) -> CGFloat { rightToLeft ? rect.maxX : rect.minX }
        guard let start = queryStart(field) else { return false }
        let titleStart = leading(title)
        let glyph = anchors[.glyph]?.midX ?? icon.midX
        let line = String(format: "columns %@ glyph=%.1f icon=%.1f query=%.1f title=%.1f\n",
                          rawValue, glyph, icon.midX, start, titleStart)
        FileHandle.standardError.write(Data(line.utf8))
        // Key hints take their own room beside Clear and the row actions, so only compare them without.
        if !field.stringValue.isEmpty, !store.numbers, let action = anchors[.trailingRowAction],
           let clear = field.subviews.first(where: { String(describing: type(of: $0)).contains("ClearButton") }) {
            let clearX = clear.convert(clear.bounds, to: nil).midX
            FileHandle.standardError.write(Data("columns \(rawValue) clear=\(clearX) action=\(action.midX)\n".utf8))
            guard abs(clearX - action.midX) <= 0.5 else { return false }
        }
        if let quote = anchors[.citationQuote], let citation = anchors[.citationText] {
            let gap = rightToLeft ? quote.minX - citation.maxX : citation.minX - quote.maxX
            // The beak centres on the citation's capitals: its ascent less half a capital below the line's top.
            let font = NSFont.systemFont(ofSize: PickerScale(store.textSize).pointSize(.title3))
            let caps = citation.minY + font.ascender - font.capHeight / 2
            FileHandle.standardError.write(Data(String(format: "columns %@ beak=%.1f caps=%.1f\n", rawValue, quote.midY, caps).utf8))
            guard abs(quote.midX - icon.midX) <= 0.5, abs(gap - PickerScale(store.textSize).iconGap) <= 0.5,
                  abs(quote.midY - caps) <= 0.5 else { return false }
        }
        if !store.numbers, let disclosure = anchors[.citationDisclosure], let action = anchors[.trailingRowAction] {
            guard abs(disclosure.midX - action.midX) <= 0.5 else { return false }
        }
        guard abs(glyph - icon.midX) <= 0.5, abs(start - titleStart) <= 0.5 else {
            FileHandle.standardError.write(Data("column mismatch \(rawValue)\n".utf8))
            return false
        }
        return true
    }

    /// Where the field editor puts the query's first character: the caret's place before it.
    /// Without the editor, the field's edge and the editor's line padding.
    private func queryStart(_ field: NSTextField) -> CGFloat? {
        guard let window = field.window else { return nil }
        let rightToLeft = field.userInterfaceLayoutDirection == .rightToLeft
        let frame = field.convert(field.bounds, to: nil)
        let padded = rightToLeft ? frame.maxX - NativeTextField.textInset : frame.minX + NativeTextField.textInset
        guard let editor = field.currentEditor() as? NSTextView else { return padded }
        func caret(at location: Int) -> CGRect {
            window.convertFromScreen(editor.firstRect(forCharacterRange: NSRange(location: location, length: 0),
                                                      actualRange: nil))
        }
        // Right to left, a Latin query starts at its left: its leading edge is the caret after it.
        let start = caret(at: 0)
        let edge = rightToLeft ? max(start.maxX, caret(at: field.stringValue.utf16.count).maxX) : start.minX
        // A query longer than the field scrolls its start out of view.
        guard start.minX >= frame.minX, start.maxX <= frame.maxX else { return padded }
        return edge
    }

    private func reportGeometry(_ stage: String, panel: PickerPanel) {
        let store = panel.store
        let message = "geometry \(stage) h=\(panel.frame.height) top=\(panel.frame.maxY) "
            + "search=\(store.anchors[.query]?.midY ?? -1) rows=\(store.rows.count)\n"
        FileHandle.standardError.write(Data(message.utf8))
    }

    /// Milliseconds since launch beside each step, for a state that stalls.
    /// The Demo with citations put in by its own picker over the sample library,
    /// as a person would: each tab with its kind of citation, and the tour ticking.
    private func runDemo(_ controller: DemoWindow?, on screen: NSScreen?) async {
        guard let controller, let window = controller.window else {
            trace("the Demo did not start")
            exit(1)
        }
        if let area = screen?.visibleFrame {
            window.setFrameOrigin(NSPoint(x: area.midX - window.frame.width / 2, y: area.midY - window.frame.height / 2))
        }
        await readyKeyWindow(window)
        var captureWindow = window
        let session = controller.session
        let store = session.store
        // Cites into one tab: each query becomes one reference of the citation, the last with Return.
        func cite(_ tab: DemoTabId, _ queries: [String], entry: Bool = false) async {
            session.document.selected = tab
            controller.summon()
            // The demo's own engine starts cold on its new folder, and may index the samples first.
            await waitFor("the demo picker over the sample library", timeout: .seconds(45)) { store.libraryReady && store.settled }
            for (index, query) in queries.enumerated() {
                store.type(query)
                await settle(store)
                if index < queries.count - 1 {
                    store.add()
                    await settle(store)
                }
            }
            let before = session.tour.done
            if entry { store.deliverBibliography() } else { store.deliver() }
            await waitFor("the citation in the document") { session.tour.done != before && !store.isDelivering }
        }
        switch self {
        case .demoNotes:
            session.document.selected = .word
            session.document.presenting = true
            controller.toggleNotes()
            guard let notes = controller.notes else {
                trace("the Presenter Notes window did not open")
                exit(1)
            }
            captureWindow = notes
        case .demoReveal:
            backdrop(behind: window)
            session.document.presenting = true
            session.document.scale = .presentation
            _ = await readyWindows { [window] }
            await cite(.latex, ["turing, 433"])
        case .demoLatex:
            await cite(.latex, ["turing", "shannon"])
        case .demoMarkdown:
            await cite(.markdown, ["shannon, 12"])
        case .demoWord:
            await cite(.word, ["kahneman"])
            await cite(.word, ["kahneman"], entry: true)
            session.document.presenting = true
            session.document.scale = .presentation
        case .demoAi:
            session.document.selected = .ai
            session.document.presenting = true
            session.document.scale = .double
            session.document.exampleTurns = 4
        case .demoAiEnd:
            // The whole conversation, so its button shows it has no step left.
            session.document.selected = .ai
            session.document.presenting = true
            session.document.scale = .presentation
            session.document.exampleTurns = SettingsDeclaration.onboarding.demo.conversation.count
        case .demoIntro, .demoSlide, .demoFit, .demoWordWays:
            // Present mode's opening slide, the first drawn slide, Word's two ways, and the last one.
            let stops = session.document.stops
            let stop: DemoStop = switch self {
            case .demoIntro: .slide(.intro)
            case .demoFit: stops[(stops.firstIndex(of: .slide(.outro)) ?? 1) - 1]
            case .demoWordWays: stops[(stops.firstIndex(of: .live(.word)) ?? 2) - 1]
            default: .slide(.explainer(0))
            }
            // One change, as the stage looks once there.
            session.document.go(stop)
            session.document.scale = .presentation
            session.document.presenting = true
            try? await Task.sleep(for: .milliseconds(600))
        case .demoOutput:
            // Presenting, the rendered notes open on the stage, not in a browser.
            await cite(.markdown, ["shannon, 12"])
            session.document.presenting = true
            session.document.scale = .presentation
            guard let tab = session.document.selectedTab else { exit(1) }
            await session.openExternal(tab)
            guard session.preview != nil else {
                trace("the rendered notes did not open in the Demo window")
                exit(1)
            }
            try? await Task.sleep(for: .seconds(1))
        case .demoShare:
            // The pack scene before its run: the draft's citations marked, the pack's card waiting.
            session.document.presenting = true
            session.document.scale = .presentation
            session.document.selected = .share
            await waitFor("the reading list's citations") { session.sceneCitations[.share] != nil }
        case .demoTour:
            // Every step, each waited for by its tick, so a step that stops ticking fails the run.
            func tick(_ event: DemoEvent) async {
                await waitFor("the tour's \(event.rawValue) tick") { session.tour.done.contains(event) }
            }
            await cite(.latex, ["turing, 433", "shannon"])
            session.document.selected = .markdown
            controller.summon()
            await waitFor("the demo picker") { store.libraryReady && store.settled }
            store.type("kahneman")
            await settle(store)
            store.useFormatOnce("apa")
            await settle(store)
            await tick(.format)
            store.togglePeek()
            await tick(.peek)
            store.togglePeek()
            store.searchInput("> open")
            await settle(store)
            await tick(.commands)
            await cite(.markdown, ["kahneman"], entry: true)
            for step in SettingsDeclaration.onboarding.demo.steps { await tick(step.id) }
            // The last tick and the progress bar finish their animation.
            try? await Task.sleep(for: .milliseconds(600))
        case .demoPresentation, .demoCheck:
            session.document.presenting = true
            session.document.scale = .presentation
            session.document.selected = self == .demoCheck ? .check : .share
            guard let tab = session.document.selectedTab,
                  let job = try? await session.runScene(tab), case .report = job.result else {
                trace("the demo scene report did not render")
                exit(1)
            }
            await waitFor("the draft's citations") { session.sceneCitations[tab.id] != nil }
        case .demoPicker:
            await cite(.latex, ["turing"])
            session.document.selected = .markdown
            controller.summon()
            await waitFor("the demo picker") { store.libraryReady && store.settled }
            store.type("vaswani")
            await settle(store)
            // The shot is a rectangle of the screen: a plain backdrop hides the desktop behind the demo.
            let panel = controller.session.panel
            backdrop(behind: window)
            if panel.level <= window.level { panel.level = .init(rawValue: window.level.rawValue + 1) }
            let windows = await readyWindows { [window, panel] }
            let frame = captureFrame(of: windows)
            reportSubtitleRegion(in: window, capture: frame)
            reportPickerRegions(store, in: panel, capture: frame)
            report(area(frame))
            return
        default: break
        }
        if controller.session.pickerIsOpen { controller.session.panel.dismiss() }
        // The system's find indicator is intentionally over the settled window.
        if self != .demoReveal { _ = await readyWindows { [captureWindow] } }
        if !session.document.presenting { reportSubtitleRegion(in: captureWindow) }
        // The OCR can mistake the three native window buttons for a word.
        let trafficLights = [NSWindow.ButtonType.closeButton, .miniaturizeButton, .zoomButton]
            .compactMap { captureWindow.standardWindowButton($0) }
            .reduce(CGRect.null) { $0.union($1.convert($1.bounds, to: nil)) }
        if !trafficLights.isNull {
            let rect = trafficLights.insetBy(dx: -DesignTokens.gapRelated, dy: -DesignTokens.gapRelated)
            reportContrastRegion("symbol", CGRect(x: rect.minX, y: captureWindow.frame.height - rect.maxY,
                                                   width: rect.width, height: rect.height),
                                 in: captureWindow, capture: captureWindow.frame)
        }
        report(self == .demoReveal ? area(captureFrame(of: [captureWindow])) : "\(captureWindow.windowNumber)")
    }

    private func trace(_ step: String) {
        let elapsed = Int(Date().timeIntervalSince(Self.launched) * 1000)
        FileHandle.standardError.write(Data("trace \(rawValue) +\(elapsed)ms \(step)\n".utf8))
    }

    private static let launched = Date()
}
