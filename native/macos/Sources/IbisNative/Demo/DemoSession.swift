import AppKit
import Combine
import CIbisNative
import Darwin
import SwiftUI

/// One run of the Ibis Demo: a settings folder of its own that the engine
/// fills with the sample library, an engine on that folder, and a picker
/// whose citations go into the Demo's documents. Optional local tools only
/// open copies from this folder, which goes away when the Demo ends.
@MainActor
final class DemoSession: ObservableObject {
    @Published private(set) var sceneResults: [DemoTabId: HomeJobState] = [:]
    /// Each scene draft's citations as the engine reads them, before any run.
    @Published private(set) var sceneCitations: [DemoTabId: [HomeCitation]] = [:]
    @Published private(set) var externalWorking = false
    /// A rendered draft shown in the Demo window itself while presenting, so
    /// a shared window shows it and nothing stays open in other apps.
    @Published var preview: URL?
    private var sceneRevision = 0
    let document: DemoDocument
    let tour = DemoTour()
    let panel: PickerPanel
    var store: PickerStore { panel.store }
    let usesSamples: Bool
    private let folder: URL
    let wordDocument: URL
    private let engine: EngineClient
    private var openedWord = false
    private var deliveringToWord = false
    private var ending = false
    private var observers: Set<AnyCancellable> = []
    /// The format the open picker showed first, so a change can tick the tour.
    private var openedFormat: (generation: UInt64, format: String)?

    nonisolated static let folderPrefix = "IbisDemo-"
    /// Demos started in this run of Ibis, so a later one never shares its
    /// Word document's name with an earlier one Word may still be closing.
    private static var started = 0

    /// The essay's name as Word shows it in its title bar: "Ibis Demo Essay",
    /// then "Ibis Demo Essay 2" for the next demo in the same run.
    static func wordDocumentName() -> String {
        started += 1
        let demo = SettingsDeclaration.onboarding.demo
        let essay = demo.tabs.first { $0.id == .word }.map { SettingsDeclaration.text($0.title) } ?? ""
        let name = [SettingsDeclaration.text(demo.title), essay, started > 1 ? "\(started)" : ""]
            .filter { !$0.isEmpty }.joined(separator: " ")
        // A file name cannot hold a slash or a colon, whatever the language.
        return name.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-") + ".docx"
    }

    /// Prepares a fresh folder through the engine and opens the demo's picker on it.
    static func start(binary: URL) -> DemoSession? {
        guard let folder = makeProfile(binary: binary, source: nil) else { return nil }
        return DemoSession(binary: binary, folder: folder, usesSamples: true)
    }

    static func importing(binary: URL, source: URL) async -> DemoSession? {
        let folder = await Task.detached(priority: .userInitiated) { makeProfile(binary: binary, source: source) }.value
        guard let folder else { return nil }
        return DemoSession(binary: binary, folder: folder, usesSamples: false)
    }

    private nonisolated static func makeProfile(binary: URL, source: URL?) -> URL? {
        // The manuscript reader opens every component without following links.
        guard let resolved = realpath(FileManager.default.temporaryDirectory.path, nil) else { return nil }
        defer { free(resolved) }
        let temporary = URL(fileURLWithPath: String(cString: resolved), isDirectory: true)
        // Also used by screenshot runs, which can overlap a separate live Demo.
        let activePrefix = "\(folderPrefix)\(ProcessInfo.processInfo.processIdentifier)-"
        for entry in (try? FileManager.default.contentsOfDirectory(at: temporary, includingPropertiesForKeys: nil)) ?? [] {
            let name = entry.lastPathComponent
            guard name.hasPrefix(folderPrefix),
                  let owner = name.dropFirst(folderPrefix.count).split(separator: "-").first.flatMap({ Int32($0) }),
                  owner > 0, kill(owner, 0) == -1, errno == ESRCH else { continue }
            try? FileManager.default.removeItem(at: entry)
        }
        let folder = temporary.appendingPathComponent(activePrefix + UUID().uuidString, isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: false,
                                                    attributes: [.posixPermissions: 0o700])
            let prepare = Process()
            prepare.executableURL = binary
            prepare.arguments = ["__demo_profile", folder.path] + [source?.path].compactMap { $0 }
            var environment = ProcessInfo.processInfo.environment
            environment["IBIS_CONFIG_DIR"] = folder.path
            prepare.environment = environment
            prepare.standardOutput = FileHandle.nullDevice
            prepare.standardError = FileHandle.nullDevice
            try prepare.run()
            prepare.waitUntilExit()
            guard prepare.terminationStatus == 0 else { throw CocoaError(.fileWriteUnknown) }
            return folder
        } catch {
            try? FileManager.default.removeItem(at: folder)
            return nil
        }
    }

    private init(binary: URL, folder: URL, usesSamples: Bool) {
        self.folder = folder
        self.usesSamples = usesSamples
        let name = Self.wordDocumentName()
        let wordDocument = folder.appendingPathComponent(name)
        self.wordDocument = wordDocument
        let document = DemoDocument()
        self.document = document
        // The document takes the citation itself, so the system's paste never runs.
        let engine = EngineClient(binary: binary, configuration: folder, nativePaste: { _, _, _ in IbisPasted },
                                  insertWord: { citation, _ in
            WordPane.insert(citation, binary: binary, configuration: folder,
                            destination: .init(path: wordDocument.path, title: nil),
                            until: .now + .milliseconds(PickerDeliveryReceiptMethod.deadlineMs))
        })
        self.engine = engine
        let receiver = DemoReceiver()
        let store = PickerStore(engine: engine, writeCitation: { grant in receiver.receive(grant) },
                                nativePasteDecision: { _, _, _ in IbisPasted })
        panel = PickerPanel(store: store, chooseLibrary: { _ in }, useLibrary: { _ in }, defaults: DemoPreferences())
        receiver.receive = { [weak self] grant in self?.insert(grant) ?? 0 }
        store.didReceiveDelivery = { [weak self] text, effect, _ in
            if effect == .pasteSent || effect == .wordInserted { NoticeHUD.shared.show(text, kind: .confirmation) }
            else if self?.deliveringToWord == true { NoticeHUD.shared.show(text) }
        }
        store.$state.sink { [weak self] state in
            Task { @MainActor in self?.observe(state) }
        }.store(in: &observers)
        store.$peek.sink { [weak self] peek in
            if peek != nil { Task { @MainActor in self?.tour.record(.peek) } }
        }.store(in: &observers)
    }

    var pickerIsOpen: Bool { panel.pickerIsOpen }
    var wordAvailable: Bool { wordApplication != nil }
    private var wordApplication: URL? { NSWorkspace.shared.urlForApplication(withBundleIdentifier: DemoExternal.word) }

    /// Word in front showing the Demo's own essay. Any other document in Word
    /// is the person's own, and their Ibis, with their library, answers it.
    var foregroundWord: NSRunningApplication? {
        guard openedWord, let app = NSWorkspace.shared.frontmostApplication,
              app.bundleIdentifier == DemoExternal.word,
              Self.showsEssay(document: AccessibilityWindow.documentURL(app), title: AccessibilityWindow.title(app),
                              essay: wordDocument) else { return nil }
        return app
    }

    /// Whether Word's focused window is the essay: by its file when Word reports
    /// one, else by its title, with or without the extension Finder may hide.
    nonisolated static func showsEssay(document: URL?, title: String?, essay: URL) -> Bool {
        if let document {
            return document.resolvingSymlinksInPath().path == essay.resolvingSymlinksInPath().path
        }
        guard let title = title?.trimmingCharacters(in: .whitespaces), !title.isEmpty else { return false }
        let name = essay.lastPathComponent
        let base = essay.deletingPathExtension().lastPathComponent
        // Word may add a state after the name, such as "[Compatibility Mode]",
        // but "Ibis Demo Essay 2" is another document.
        return title == name || title == base || title.hasPrefix(name + " ") || title.hasPrefix(base + " [")
    }

    func openExternal(_ tab: DemoTab) async {
        guard !externalWorking, !ending else { return }
        externalWorking = true
        defer {
            externalWorking = false
            if ending { cleanFolder() }
        }
        let declaration = SettingsDeclaration.onboarding.demo
        let source = document.source(for: tab)
        let folder = self.folder
        let binary = engine.binary
        let library = folder.appendingPathComponent(usesSamples ? "Sample References.json" : "Demo Library Copy.json")
        do {
            switch tab.id {
            case .word:
                guard let word = wordApplication else {
                    NoticeHUD.shared.show(SettingsDeclaration.text(declaration.wordUnavailable))
                    return
                }
                let file = wordDocument
                try await Task.detached { try DemoExternal.wordDocument(file, source: source) }.value
                guard !ending else { return }
                let options = NSWorkspace.OpenConfiguration()
                options.addsToRecentItems = false
                _ = try await NSWorkspace.shared.open([file], withApplicationAt: word, configuration: options)
                openedWord = true
            case .markdown:
                guard let tool = DemoExternal.executable("pandoc", setting: "IBIS_DEMO_PANDOC") else {
                    NoticeHUD.shared.show(SettingsDeclaration.text(declaration.markdownUnavailable))
                    return
                }
                let file = try await Task.detached {
                    try DemoExternal.markdown(source, tool: tool, library: library, folder: folder)
                }.value
                try show(file)
            case .latex:
                guard let tool = DemoExternal.executable("latexmk", setting: "IBIS_DEMO_LATEXMK") else {
                    NoticeHUD.shared.show(SettingsDeclaration.text(declaration.latexUnavailable))
                    return
                }
                let file = try await Task.detached {
                    try DemoExternal.latex(source, tool: tool, binary: binary, library: library, folder: folder)
                }.value
                try show(file)
            default:
                break
            }
        } catch {
            if !ending { NoticeHUD.shared.show(SettingsDeclaration.text(declaration.externalFailed)) }
        }
    }

    private func show(_ file: URL) throws {
        guard !ending else { return }
        if document.presenting {
            preview = file
        } else if !NSWorkspace.shared.open(file) {
            throw CocoaError(.fileReadUnknown)
        }
    }

    /// Opens the picker over the document, for the tab in front.
    func summon(over window: NSWindow?) {
        guard !store.isDelivering else { return }
        if let word = foregroundWord {
            if panel.pickerIsOpen { panel.dismiss() }
            deliveringToWord = true
            let name = word.localizedName ?? wordDocument.lastPathComponent
            store.pinnedDestination = (name: name, decision: IbisPasted)
            panel.pinned = (app: DemoExternal.word, name: name, screen: PickerPlacement.targetScreen(for: word))
            panel.summon()
            return
        }
        guard let tab = document.selectedTab, let app = tab.app else { return }
        if panel.pickerIsOpen { panel.dismiss() }
        deliveringToWord = false
        let name = SettingsDeclaration.text(tab.title)
        document.target = tab.id
        store.pinnedDestination = (name: name, decision: IbisPasted)
        panel.pinned = (app: app, name: name, screen: window?.screen)
        panel.summon()
    }

    func manuscript(_ tab: DemoTab) -> String? {
        guard let name = tab.manuscript else { return nil }
        return try? String(contentsOf: folder.appendingPathComponent(name), encoding: .utf8)
    }

    func runScene(_ tab: DemoTab) async throws -> HomeJobState {
        guard let name = tab.manuscript else { throw CocoaError(.fileReadNoSuchFile) }
        let revision = sceneRevision
        let path = folder.appendingPathComponent(name).path
        let work: HomeWork = tab.id == .check ? .checkDocumentLocal(path: path) :
            .share(destination: nil, folder: nil, numbered: nil, pdfs: false, referenceFiles: true, source: .document(path: path), style: nil)
        let job = try await runHome(work)
        if revision == sceneRevision { sceneResults[tab.id] = job }
        return job
    }

    /// Reads a scene draft's citations through the engine's local check, so
    /// the scene can mark them in the draft and name the works they cite.
    /// The draft never changes, so this runs once a demo.
    func readCitations(_ tab: DemoTab) async {
        guard sceneCitations[tab.id] == nil, let name = tab.manuscript else { return }
        let path = folder.appendingPathComponent(name).path
        guard let job = try? await runHome(.checkDocumentLocal(path: path)),
              case let .report(report) = job.result, !ending else { return }
        sceneCitations[tab.id] = report.citations ?? []
    }

    /// The engine runs one Home job at a time, so the Demo's jobs take turns.
    private var homeBusy = false
    private var homeWaiting: [CheckedContinuation<Void, Never>] = []

    private func runHome(_ work: HomeWork) async throws -> HomeJobState {
        while homeBusy { await withCheckedContinuation { homeWaiting.append($0) } }
        homeBusy = true
        defer {
            homeBusy = false
            if !homeWaiting.isEmpty { homeWaiting.removeFirst().resume() }
        }
        try Task.checkCancellation()
        var job = try await engine.startHome(HomeStartRequest(language: PickerWords.language, libraryFile: nil, work: work))
        while job.running {
            try Task.checkCancellation()
            try await Task.sleep(for: .milliseconds(100))
            job = try await engine.homeJob(job.id, cancel: false)
        }
        try Task.checkCancellation()
        return job
    }

    func togglePicker(over window: NSWindow?) {
        if panel.pickerIsOpen { panel.dismiss() } else { summon(over: window) }
    }

    func reset() {
        if panel.pickerIsOpen { panel.dismiss() }
        sceneRevision += 1
        sceneResults.removeAll()
        preview = nil
        document.reset()
        tour.reset()
    }

    func replayScene() async {
        guard let tab = document.selectedTab, !externalWorking, !store.isDelivering, !ending else { return }
        if panel.pickerIsOpen { panel.dismiss() }
        if tab.id == .word && openedWord {
            externalWorking = true
            defer {
                externalWorking = false
                if ending { cleanFolder() }
            }
            let file = wordDocument
            let folder = self.folder
            do {
                try await Task.detached {
                    try DemoExternal.closeWordDocument(file, folder: folder)
                    try FileManager.default.removeItem(at: file)
                }.value
                openedWord = false
            } catch {
                if !ending { NoticeHUD.shared.show(PickerWords.text(.requestFailed)) }
                return
            }
        }
        guard !ending else { return }
        sceneRevision += 1
        sceneResults[tab.id] = nil
        preview = nil
        document.reset(tab)
    }

    func end() {
        guard !ending else { return }
        ending = true
        sceneRevision += 1
        observers.removeAll()
        panel.dismiss()
        panel.orderOut(nil)
        if !externalWorking { cleanFolder() }
    }

    private func cleanFolder() {
        guard openedWord else {
            try? FileManager.default.removeItem(at: folder)
            return
        }
        let folder = self.folder
        let file = wordDocument
        Task.detached {
            try? DemoExternal.closeWordDocument(file, folder: folder)
            try? FileManager.default.removeItem(at: folder)
        }
    }

    private func observe(_ state: PickerState?) {
        guard let state else { return }
        if state.palette != nil { tour.record(.commands) }
        guard let format = state.format else { return }
        let generation = store.openingGeneration
        if let openedFormat, openedFormat.generation == generation {
            if openedFormat.format != format { tour.record(.format) }
        } else {
            openedFormat = (generation, format)
        }
    }

    /// A granted delivery: the citation, or a bibliography entry, goes in where the cursor is.
    private func insert(_ grant: PickerDeliverResult) -> UInt32 {
        // Only the checked Word field operation may write the live document.
        guard !deliveringToWord else { return 0 }
        let entry = store.state?.screen.preview?.entry?.text
        let bibliography = entry != nil && grant.text == entry
        guard document.insert(grant, asEntry: bibliography) else { return 0 }
        if bibliography {
            tour.record(.bibliography)
        } else {
            tour.record(.cite)
            let citation = store.citation
            if citation.count > 1 { tour.record(.add) }
            if citation.contains(where: { $0.details.locator != nil }) { tour.record(.locator) }
        }
        return 1
    }
}

/// Hands a granted delivery to the session once it exists.
@MainActor
private final class DemoReceiver {
    var receive: ((PickerDeliverResult) -> UInt32)?
    func receive(_ grant: PickerDeliverResult) -> UInt32 { receive?(grant) ?? 0 }
}

/// The demo picker's remembered place stays in memory, apart from the person's own.
private final class DemoPreferences: PreferenceStore {
    private var values: [String: Any] = [:]
    func object(forKey key: String) -> Any? { values[key] }
    func dictionary(forKey key: String) -> [String: Any]? { values[key] as? [String: Any] }
    func integer(forKey key: String) -> Int { values[key] as? Int ?? 0 }
    func set(_ value: Any?, forKey key: String) { values[key] = value }
    func removeObject(forKey key: String) { values[key] = nil }
    func synchronize() -> Bool { true }
}

/// The tour's ticks: each step's event, once the picker has done it.
@MainActor
final class DemoTour: ObservableObject {
    @Published private(set) var done: Set<DemoEvent> = []

    func record(_ event: DemoEvent) {
        if !done.contains(event) { done.insert(event) }
    }

    func reset() { done = [] }
}
