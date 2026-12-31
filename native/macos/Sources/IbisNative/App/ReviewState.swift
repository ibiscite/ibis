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
    case filters
    case filteredOut = "filtered-out"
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
    case settingsSearch = "settings-search"
    case settingsUpdates = "settings-updates"
    case settingsUpdatesReady = "settings-updates-ready"
    case welcomeLibrary = "welcome-library"
    case welcomePractice = "welcome-practice"
    case welcomeLanded = "welcome-landed"
    case welcomeRecording = "welcome-recording"
    case welcomeSmall = "welcome-small"
    case welcomePage = "welcome-page"
    case welcomeStyle = "welcome-style"
    case welcomeChosen = "welcome-chosen"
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
    case settingsShortcutConflict = "settings-shortcut-conflict"
    case previewLink = "preview-link"
    case settingsPicker = "settings-picker"
    case chosenExpanded = "chosen-expanded"

    private struct ScenarioList: Decodable {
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
        case library, pdf, none, missing, unreadable, blockedProfile, checkLibrary, reviewChanges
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
        case .choose, .practice, .permission: return .firstRun
        default: return showsWelcome ? .firstRun : .picker
        }
    }

    private var showsWelcome: Bool {
        switch self {
        case .welcome, .welcomeSmall, .welcomeLibrary, .welcomePractice, .welcomeLanded,
             .welcomePage, .welcomeStyle, .welcomeChosen, .welcomeReady, .welcomeRecording: true
        default: false
        }
    }

    private var fixture: Fixture {
        if showsWelcome { return .none }
        if let scenario = Self.scenarioList?.scenarios.first(where: { $0.id == rawValue }) {
            return scenario.library == "ready" ? .library : Fixture(rawValue: scenario.library) ?? .none
        }
        switch self {
        case .choose, .practice, .permission,
             .demoLatex, .demoMarkdown, .demoWord, .demoAi, .demoAiEnd, .demoPicker, .demoTour, .demoPresentation, .demoCheck, .demoShare, .demoOutput, .demoIntro, .demoSlide, .demoFit, .demoWordWays,
             .demoNotes, .demoReveal: return .none
        case .missingLibrary: return .missing
        case .unreadableLibrary: return .unreadable
        case .previewLink, .peekPdf, .peekPdfFind, .homeAdd, .home: return .pdf
        case .homeCheckLibrary: return .checkLibrary
        case .homeReviewChanges: return .reviewChanges
        case .settingsEngineFailure: return .blockedProfile
        default: return .library
        }
    }

    var capturesKeyWindow: Bool {
        settingsPane != nil || showsWelcome || surface == .home || self == .previewLink
            || [.keyHelp, .citationVerification, .citationVerificationFixed, .peekPdf, .peekPdfFind].contains(self)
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

    private var settingsPane: SettingsPane? {
        switch self {
        case .settingsGeneral, .settingsGeneralLarger, .settingsEngineFailure, .settingsGeneralIncreaseContrast,
             .settingsSearch, .settingsShortcutConflict: .general
        case .settingsAppearance, .settingsAppearanceLarger, .settingsPicker: .picker
        case .settingsIncreaseContrast, .settingsRightToLeft: .general
        case .settingsCiting: .citing
        case .settingsObsidian: .editors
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

    /// Cites the review library, with one key it lacks.
    private static let inventedManuscript = """
    # Field notes

    The invented coast keeps moving [@tidal-notebook, p. 4].

    A later survey reads the tide line as a record [see @tidal-notebook, ch. 2]. One source is not in the library yet [@marsh2024].
    """

    /// A small invented `.bib` with a journal spelled two ways, unprotected capitals and loose keys.
    /// Review uses only invented replies. It never requests vault access.
    private func showIntegrationsForReview() {
        if self == .welcomeReady || self == .welcomeRecording {
            let button = IntegrationButton(action: .setUpWord, before: nil, label: PickerWords.text(.settingsWordSetUp),
                                           open: nil, progress: nil)
            IntegrationPane.word.showForReview(IntegrationResult(
                button: button, copies: nil, docsServer: nil, problem: nil, status: PickerWords.text(.settingsWordNeeded),
                vaults: [], wordServer: nil))
            return
        }
        guard self == .settingsObsidian else { return }
        let folder = "/Users/mira/Documents/"
        let update = IntegrationButton(action: .updateVault(path: folder + "Lecture Notes"), before: nil,
                                       label: PickerWords.text(.settingsObsidianUpdate), open: nil, progress: nil)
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
            button: nil, copies: nil, docsServer: nil, problem: PickerWords.text(.requestFailed),
            status: "", vaults: [on, old, disabled, off], wordServer: nil))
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

    func run(panel: CitationWindow, engine: EngineClient, settings: NativeSettingsWindow, welcome: () -> WelcomeWindow,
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
                await waitFor("the Add Reference sheet") {
                    window.attachedSheet?.isVisible == true && store.reviewSheet[.systemButton] != nil
                }
                if let sheet = window.attachedSheet {
                    _ = await readyWindows { [sheet] }
                    reportSheetRegions(sheet, parent: window, button: store.reviewSheet[.systemButton])
                    report("\(sheet.windowNumber)")
                }
                return
            }
            if self == .homeShare || self == .homeShareDraft {
                if self == .homeShareDraft {
                    store.setLibraryFilter(\.query, to: "shore")
                    await waitFor("the draft's references") { store.library?.query.query == "shore" }
                    guard let rows = store.library?.rows, !rows.isEmpty else { exit(1) }
                    store.setDraft(rows.map(\.item))
                    store.shareDraft()
                } else {
                    await waitFor("the references to share") { !store.libraryLoading && !store.libraryRows.isEmpty }
                    store.shareShown()
                }
                await waitFor("the Share sheet and draft summary") {
                    window.attachedSheet?.isVisible == true && !store.busy
                        && store.card?.rows.contains { $0.preview?.selectable == true } == true
                }
                if let sheet = window.attachedSheet {
                    _ = await readyWindows { [sheet] }
                    report("\(sheet.windowNumber)")
                }
                return
            }
            if self == .homeReviewChanges || self == .homeCheckLibrary {
                if self == .homeCheckLibrary {
                    let check = { store.overview?.actions.first { $0.labelId == "home-check-library" } }
                    await waitFor("the library check") { check() != nil && !store.busy }
                    if let action = check() { store.perform(action) }
                    await waitFor("the library report") {
                        store.reports[.library]?.findings.contains { $0.text.contains("not-a-doi") } == true
                            && !store.busy && store.inlineReview() != nil
                    }
                    _ = await readyWindows { [window] }
                    reportSidebarRegions(store.reviewSidebar, in: window)
                    reportFieldRegions(in: window, capture: window.frame)
                    report("\(window.windowNumber)")
                    return
                } else {
                    let tidy = { store.overview?.actions.first { $0.labelId == "home-tidy-file" } }
                    await waitFor("the library tools") { tidy() != nil && !store.busy }
                    if let action = tidy() { store.perform(action) }
                }
                await waitFor("the Review Changes sheet") {
                    window.attachedSheet?.isVisible == true && store.reviewSheet[.systemButton] != nil
                }
                if let sheet = window.attachedSheet {
                    _ = await readyWindows { [sheet] }
                    reportSheetRegions(sheet, parent: window, button: store.reviewSheet[.systemButton])
                    report("\(sheet.windowNumber)")
                }
                return
            }
            if self == .homeBibliography {
                store.show(.cited)
                await waitFor("the cited references") {
                    store.library?.query.list == .cited && !store.libraryRows.isEmpty && !store.libraryLoading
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
        if self == .permission {
            let guide = PermissionHelper.shared.showForReview()
            backdrop(behind: guide)
            _ = await readyWindows { [guide] }
            report(area(captureFrame(of: [guide])))
            return
        }
        showIntegrationsForReview()
        if showsWelcome {
            let welcome = welcome()
            welcome.showWindow(nil)
            guard let window = welcome.window else { return }
            await waitFor("the Welcome window to load", timeout: .seconds(30)) { welcome.loadForReview() }
            switch self {
            case .welcome, .welcomeSmall:
                if self == .welcomeSmall { window.setContentSize(window.contentMinSize) }
                welcome.setup.sceneTime = WelcomeStage.end
                await waitFor("the sample citation to land") { welcome.setup.sampleReady }
            case .welcomeLibrary, .welcomeChosen:
                welcome.showMomentForReview(.library)
            case .welcomeReady, .welcomeRecording:
                welcome.showMomentForReview(.ready)
            default:
                welcome.showMomentForReview(.cite)
            }
            if let area = screen?.visibleFrame {
                window.setFrameOrigin(NSPoint(x: area.midX - window.frame.width / 2,
                                              y: area.midY - window.frame.height / 2))
            }
            await welcome.setup.settle()
            if self == .welcomeChosen {
                guard let file = Self.inventedFile("Invented References.bib", "@book{reed, title={Marshes}, author={Reed, Mira}, year={2024}}"),
                      let saved = try? await engine.chooseLibrary(file) else { trace("could not choose the review library"); return }
                welcome.didSave(saved)
            }
            if self == .welcomeLanded || self == .welcomePage || self == .welcomeStyle {
                await citeOnPage(welcome, panel: panel)
                if self != .welcomeLanded {
                    welcome.setup.send(.next)
                    await welcome.setup.settle()
                    await citeOnPage(welcome, panel: panel)
                }
                if self == .welcomeStyle {
                    welcome.setup.send(.next)
                    await welcome.setup.settle()
                    await waitFor("the practice bibliography") {
                        welcome.setup.papers[welcome.setup.output]?.references.count == 2
                    }
                }
            }
            await readyKeyWindow(window)
            if self == .welcomeRecording { welcome.recordShortcut() }
            if let button = welcome.reviewAnchors[.systemButton] {
                reportContrastRegion("default-button", button, in: window, capture: window.frame)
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
                    settings.pane == .citing && window.title == settings.pageTitle && settings.reviewSidebar[.measure("settings-search-reveal")] != nil
                }
            }
            if self == .settingsAboutLinks {
                settings.showAboutLinksForReview()
                await waitFor("the Links detail and Back button") {
                    window.title != settings.pageTitle && window.toolbar?.visibleItems?.isEmpty == false
                }
            }
            await readyKeyWindow(window)
            if self == .settingsShortcutConflict {
                await showShortcutConflict(settings, in: window)
                await readyKeyWindow(window)
            }
            if self == .settingsObsidian {
                await scrollSettings(window, from: "obsidian-first", through: "obsidian-last") { settings.reviewSidebar }
                await readyKeyWindow(window)
            }
            if settingsPane == .picker {
                await waitFor("the live picker sample") {
                    settings.pane == .picker && settings.reviewSidebar[.measure("appearance-preview")] != nil
                }
            }
            reportSidebarRegions(settings.reviewSidebar, in: window)
            report("\(window.windowNumber)")
            return
        }
        let store = panel.store
        let scenarioID = switch self {
        case .citationDetails, .chosenExpanded, .chosenOne, .chosenNoMatches, .chosenReduceTransparency: "chosen"
        default: rawValue
        }
        let scenario = Self.scenarioList?.scenarios.first { $0.id == scenarioID }
        panel.pinned = ("example.review", "Review", screen)
        panel.choosingLibrary = true
        if self == .referenceAddition {
            guard let file = Self.inventedFile("Invented References.bib", "@book{reed,title={Marshes}}") else { exit(1) }
            store.file = file
        }
        panel.summon()
        await settle(store)
        let additions = (scenario?.add ?? []).prefix(self == .chosenOne ? 1 : .max)
        for (index, query) in additions.enumerated() {
            store.type(query)
            await settle(store)
            await press("add", in: store)
            // An unmatched query suspends formatting. Let Add finish first.
            await waitFor("the chosen citation") {
                store.settled && store.citation.filter(\.added).count == index + 1
                    && store.scene?.citation?.text?.isEmpty == false && !store.isDelivering
            }
        }
        let queries = scenario?.queries ?? [scenario?.query ?? reviewSearch].compactMap { $0 }
        for query in self == .chosenNoMatches ? ["zzqxv"] : queries where query != panel.field.stringValue {
            store.type(query)
            await settle(store)
        }
        switch self {
        case .chosenExpanded:
            store.referencesExpanded = true
        case .citationDetails, .details:
            await press("cmd-CitationDetails", in: store)
            guard case .details = store.scene?.panel else { exit(1) }
        case .peek:
            await press("cmd-Peek", in: store)
            guard store.scene?.peek != nil else { exit(1) }
        case .keyHints:
            guard store.scene?.marked != nil else { exit(1) }
            store.numbering = true
        case .referenceAddition:
            await press("save-entry", in: store)
            guard store.scene?.buttons.contains(where: { $0.id == "confirm-save" && $0.off == nil }) == true else { exit(1) }
        case .keyHelp, .citationVerification, .citationVerificationFixed:
            if self == .keyHelp {
                guard panel.showShortcuts() else { exit(1) }
            } else {
                guard let actions = try? MacSystemActions.running() else { exit(1) }
                let text = "See (Iwata, 2016) and (Miro, 2024).\nVale, M. (2020). Reading the tide line."
                let model = CitationVerification(text: text, file: store.file?.path, actions: actions)
                panel.showCitationVerification(model)
                await waitFor("citation verification rows") { model.review?.rows.count == 3 }
                if self == .citationVerificationFixed {
                    guard let index = model.review?.rows.firstIndex(where: { !$0.fix.isEmpty }) else { exit(1) }
                    await model.fix(index)
                    guard model.review?.rows[index].fixed == true else { exit(1) }
                }
            }
            await captureSheet(on: panel)
            return
        case .peekPdf, .peekPdfFind:
            guard let scene = store.scene, let row = scene.marked else { exit(1) }
            store.press(.button(id: "read-paper", on: .row(row: row)), on: scene)
            await waitFor("the PDF reader") { panel.companion?.isReady == true && panel.companion?.window?.isVisible == true }
            guard let reader = panel.companion, let window = reader.window else { exit(1) }
            if self == .peekPdfFind {
                reader.showFind = true
                reader.query = "harbour"
                reader.find("harbour", moveToFirst: true)
                await waitFor("the first search match") { reader.currentMatch != nil }
            }
            await waitFor("the PDF page") { reader.pageInfo[reader.current.page] != nil }
            await waitFor("the page citation") { reader.canSubmit && reader.citation != nil }
            await readyKeyWindow(window)
            reportSubtitleRegion(in: window)
            reportFieldRegions(in: window, capture: window.frame)
            report("\(window.windowNumber)")
            return
        case .previewLink:
            guard let file = store.file,
                  let library = Self.inventedFile("Unlinked.bib", "@book{tidal,title={The Tidal Notebook},author={Lee, Ada},year={2026}}")
            else { exit(1) }
            let pdf = file.deletingLastPathComponent().appendingPathComponent("tidal-notebook.pdf")
            let reader = PreviewReader(client: PreviewClient(engine: engine),
                request: PreviewOpenRequest(target: .file(pdf), libraryFile: library.path))
            let controller = PreviewWindow(reader: reader, closed: {})
            controller.showWindow(nil)
            await waitFor("the loose PDF") { reader.isReady }
            await waitFor("the reference sheet") {
                if reader.linking == nil { reader.act(.linkReference) }
                return reader.linking != nil
            }
            reader.linking?.send(.search(query: "tidal"))
            await waitFor("the invented reference") {
                reader.linking?.dialog.query == "tidal" && reader.linking?.dialog.rows.isEmpty == false
            }
            guard let window = controller.window else { exit(1) }
            await captureSheet(on: window)
            return
        default: break
        }
        if let filter = scenario?.formatQuery ?? scenario?.actionQuery {
            await press(scenario?.formatQuery == nil ? "cmd-Actions" : "cmd-Format", in: store)
            // A pending citation preview may arrive before the menu. Never type
            // the format filter into the reference search.
            await waitFor("the menu search field") {
                if case .menu = store.scene?.panel { return true }
                return false
            }
            if !filter.isEmpty {
                panel.focusSearch()
                guard let editor = panel.firstResponder as? NSTextView, let search = editor.delegate as? NSSearchField
                else { trace("no menu search editor"); exit(1) }
                search.stringValue = filter
                panel.controlTextDidChange(Notification(name: NSControl.textDidChangeNotification, object: search))
                await waitFor("the filtered menu and sample") {
                    guard case let .menu(_, shown, _, _, preview, _) = store.scene?.panel else { return false }
                    return shown == filter && (scenario?.formatQuery == nil || preview?.citation != nil)
                }
            }
        }
        backdrop(behind: panel, on: screen)
        await readyKeyWindow(panel)
        if !additions.isEmpty && self != .citationDetails {
            await waitFor("the chosen citation") {
                store.reviewAnchors[.citationText] != nil
                    && (self != .chosenNoMatches || store.reviewAnchors[.delivery] != nil)
            }
        }
        if self == .peek && store.scene?.peek == nil { trace("closed before capture"); exit(1) }
        let capture = captureFrame(of: [panel])
        // Vision sometimes reads the books and the quotation mark as short
        // words. Include their clear space, stopping before adjacent text.
        if !panel.libraryButton.isHiddenOrHasHiddenAncestor {
            let gap = DesignTokens.gapTight
            let icon = panel.libraryButton.convert(panel.libraryButton.bounds, to: nil).insetBy(dx: -gap, dy: -gap)
            reportContrastRegion("symbol", CGRect(x: icon.minX, y: panel.frame.height - icon.maxY,
                                                   width: icon.width, height: icon.height), in: panel, capture: capture)
        }
        for (anchor, rect) in store.reviewAnchors {
            switch anchor {
            case .citationQuote:
                let padding = DesignTokens.gapRelated
                reportContrastRegion("symbol", rect.insetBy(dx: -padding, dy: -padding), in: panel, capture: capture)
            case .symbol: reportContrastRegion("symbol", rect, in: panel, capture: capture)
            case .delivery:
                reportContrastRegion("disabled-button", rect, in: panel, capture: capture)
            default: break
            }
        }
        report(area(capture))
    }

    /// The search of a state that the list shared by the three systems doesn't name.
    private var reviewSearch: String? {
        switch self {
        case .search, .draft, .details, .resultsRightToLeft: "shore"
        case .keyHints, .keyHelp, .larger: "invented"
        case .peekPdf, .peekPdfFind: "tidal notebook"
        case .referenceAddition: "@book{invented,title={The Lanternmaker's Atlas},author={Vale, Ada},year={2026},publisher={Invented Press}}"
        case .resultsOne: "tide line"
        case .resultsMany: "the"
        case .resultsLongTitle: "cartographies"
        default: nil
        }
    }

    private func captureSheet(on window: NSWindow) async {
        await waitFor("the review sheet") { window.attachedSheet?.isVisible == true }
        guard let sheet = window.attachedSheet else { exit(1) }
        _ = await readyWindows { [sheet] }
        reportSheetRegions(sheet, parent: window)
        reportFieldRegions(in: sheet, capture: window.frame)
        report("\(sheet.windowNumber)")
    }

    private func press(_ button: String, in store: SceneDriver) async {
        guard let scene = store.scene, scene.buttons.contains(where: { $0.id == button && $0.off == nil }) else { exit(1) }
        store.press(.button(id: button, on: nil), on: scene)
        await waitFor("the next drawing") { store.scene?.number != scene.number }
        await settle(store)
    }

    private func backdrop(behind panel: NSWindow, on display: NSScreen? = nil) {
        guard let screen = display ?? panel.screen ?? NSScreen.main else { return }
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

    /// The windows' union in screen points from the top left, as `screencapture -R` takes it.
    private func area(of windows: [NSWindow]) -> String? {
        guard !windows.isEmpty else { return nil }
        return area(captureFrame(of: windows))
    }

    private func captureFrame(of windows: [NSWindow]) -> CGRect {
        let frame = windows.map(\.frame).reduce(CGRect.null) { $0.union($1) }
            .insetBy(dx: -Self.capturePadding, dy: -Self.capturePadding)
        guard let display = (Self.backdropWindow?.screen ?? windows.first?.screen)?.visibleFrame else { return frame }
        let shown = frame.intersection(display)
        // A window that opened on another display has no part here.
        return shown.isNull ? frame : shown
    }

    private func area(_ frame: CGRect) -> String {
        let top = NSScreen.screens.first?.frame.maxY ?? frame.maxY
        return "rect \(Int(frame.minX)),\(Int(top - frame.maxY)),\(Int(frame.width)),\(Int(frame.height))"
    }

    /// OCR uses a normalized rectangle measured from the image's bottom left.
    private func reportContrastRegion(_ role: String, _ frame: CGRect, in window: NSWindow, capture: CGRect) {
        guard !frame.isEmpty else { return }
        let bounds = [(window.frame.minX + frame.minX - capture.minX) / capture.width,
                      (window.frame.maxY - frame.maxY - capture.minY) / capture.height,
                      frame.width / capture.width, frame.height / capture.height]
        print("contrast-region " + ([role] + bounds.map { String(Double($0)) }).joined(separator: ","))
    }

    private func reportSidebarRegions(_ anchors: [ReviewAnchor: CGRect], in window: NSWindow) {
        for (anchor, region) in anchors {
            switch anchor {
            case .systemSelection: reportContrastRegion("sidebar-selection", region, in: window, capture: window.frame)
            case .sidebarIcon: reportContrastRegion("symbol", region, in: window, capture: window.frame)
            case .symbol:
                // The miniature's magnifier is smaller than Vision's smallest letter box.
                let padding = DesignTokens.gapTight
                reportContrastRegion("symbol", region.insetBy(dx: -padding, dy: -padding), in: window, capture: window.frame)
            default: break
            }
        }
    }

    /// The window subtitle, which macOS draws in its own secondary ink.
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
    private func reportSheetRegions(_ sheet: NSWindow, parent: NSWindow, button: CGRect? = nil) {
        let capture = parent.frame
        let frame = sheet.frame
        let local = CGRect(x: frame.minX - capture.minX, y: capture.maxY - frame.maxY,
                           width: frame.width, height: frame.height)
        reportContrastRegion("active-sheet", local, in: parent, capture: capture)
        if let button {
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

    private func settle(_ store: SceneDriver) async {
        await store.dismissal?.value
        await waitFor("the picker scene") { store.settled }
    }

    private func scrollSettings(_ window: NSWindow, from start: String, through end: String, anchors: () -> [ReviewAnchor: CGRect]) async {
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
            if let first = found[.measure(start)], let last = found[.measure(end)] {
                if first.minY >= top + margin, last.maxY <= height - margin { return }
                // Leave the controls above a sample visible. A long list starts at its header.
                origin.y += start == end ? last.maxY - (height - margin * 2) : first.minY - (top + margin * 2)
            } else {
                origin.y += clip.bounds.height / 3
            }
            clip.scroll(to: origin)
            form.reflectScrolledClipView(clip)
            try? await Task.sleep(for: .milliseconds(150))
        }
        trace("timeout waiting for \(start) through \(end) in view")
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

    private func citeOnPage(_ welcome: WelcomeWindow, panel: CitationWindow) async {
        guard let words = welcome.setup.practiceWords else { return }
        panel.summonPractice(welcome.setup)
        await waitFor("the sample picker to load") { panel.store.settled && panel.store.practiceDestination != nil }
        panel.store.type(words)
        await waitFor("the sample citation preview") { panel.store.settled && panel.store.scene?.citation?.text != nil }
        await press("cite", in: panel.store)
        await waitFor("the sample citation on the page") { welcome.setup.landed && !panel.pickerIsOpen }
    }

    private func readyKeyWindow(_ window: NSWindow) async {
        NSApp.activate(ignoringOtherApps: true)
        window.makeKeyAndOrderFront(nil)
        _ = await readyWindows { NSApp.isActive && window.isKeyWindow ? [window] : [] }
    }

    private func showShortcutConflict(_ settings: NativeSettingsWindow, in window: NSWindow) async {
        let other = HotKey {}
        defer { withExtendedLifetime(other) {} }
        guard let shortcut = try? OpeningShortcut.parse("Control+Alt+Shift+Command+F20") else { exit(1) }
        // A shortcut already taken by another app is also a real conflict.
        _ = other.register(shortcut)
        guard let event = NSEvent.keyEvent(
                with: .keyDown, location: .zero, modifierFlags: shortcut.modifiers, timestamp: 0,
                windowNumber: window.windowNumber, context: nil, characters: shortcut.menuKey,
                charactersIgnoringModifiers: shortcut.menuKey, isARepeat: false, keyCode: shortcut.resolvedCode()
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
            await waitFor("the demo picker over the sample library", timeout: .seconds(45)) { store.settled }
            for (index, query) in queries.enumerated() {
                store.type(query)
                await settle(store)
                if index < queries.count - 1 {
                    await press("add", in: store)
                    await settle(store)
                }
            }
            let before = session.tour.done
            await press(entry ? "cmd-DeliverBibliography" : "cite", in: store)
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
            await waitFor("the demo picker") { store.settled }
            store.type("kahneman")
            await settle(store)
            await press("cmd-Format", in: store)
            await press("style-apa", in: store)
            await settle(store)
            await tick(.format)
            await tick(.peek)
            await press("cmd-Actions", in: store)
            await settle(store)
            if let scene = store.scene { store.press(.filter(text: "open"), on: scene) }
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
                  let job = try? await session.runScene(tab), job.result != nil else {
                trace("the demo scene report did not render")
                exit(1)
            }
            await waitFor("the draft's citations") { session.sceneCitations[tab.id] != nil }
        case .demoPicker:
            await cite(.latex, ["turing"])
            session.document.selected = .markdown
            controller.summon()
            await waitFor("the demo picker") { store.settled }
            store.type("vaswani")
            await settle(store)
            // The shot is a rectangle of the screen: a plain backdrop hides the desktop behind the demo.
            let panel = controller.session.panel
            backdrop(behind: window)
            if panel.level <= window.level { panel.level = .init(rawValue: window.level.rawValue + 1) }
            let windows = await readyWindows { [window, panel] }
            let frame = captureFrame(of: windows)
            reportSubtitleRegion(in: window, capture: frame)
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
        report(capture == .rect ? area(captureFrame(of: [captureWindow])) : "\(captureWindow.windowNumber)")
    }

    private func trace(_ step: String) {
        let elapsed = Int(Date().timeIntervalSince(Self.launched) * 1000)
        FileHandle.standardError.write(Data("trace \(rawValue) +\(elapsed)ms \(step)\n".utf8))
    }

    private static let launched = Date()
}
