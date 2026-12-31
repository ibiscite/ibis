import AppKit
import CIbisNative
import Combine
import UniformTypeIdentifiers

/// A drawing belongs to one connection and opening. Capture input before waiting for any RPC.
@MainActor
final class SceneDriver: ObservableObject {
    let engine: EngineClient
    weak var window: CitationWindow?
    @Published private(set) var scene: PickerScene?
    @Published private(set) var catalog: PickerOpenResult?
    @Published var appearance: Appearance = .system
    @Published var textSize: TextSize = .default
    @Published var homeShortcuts: [HomeShortcut] = []
    var pickerPlacement: OpeningPlacement = .sentence
    var pickerSize: PickerSize = .standard
    var scale: PickerScale { PickerScale(window: scene?.size ?? pickerSize, text: textSize) }
    var file: URL?
    var historyEnabled = false
    var smallSurprises = false
    var libraryComing = false
    var didDeliver: (() -> Void)?
    var showCited: (() -> Void)?
    var checkLibrary: (() -> Void)?
    var checkDocument: ((URL) -> Void)?
    var addReference: (() -> Void)?
    var didReceiveDelivery: ((String, DeliveryEffect) -> Void)?
    var login: LoginItem?
    var report: CrashReport?
    var readyVersion: (() -> String?)?
    var restartUpdate: ((String) async -> Bool)?
    var useOwnLibrary: (() -> Bool)?
    var practiceProgress: ((PracticeProgress) -> Void)?
    var practiceCompleted: ((String, [CitationItem]) -> Bool)?
    var editor: String? { request?.editor }
    var practiceDestination: String? { request?.practice == nil ? nil : "sample" }
    var citation: [PickerReference] { scene?.citation?.references ?? [] }
    var references: [PickerRow] { scene?.sections.flatMap(\.rows) ?? [] }
    var previewClient: PreviewClient { PreviewClient(engine: engine) }
    var previewConnection: () -> Bool {
        let generation = openingGeneration
        return { [weak self] in self?.openingGeneration == generation && self?.window?.isVisible == true }
    }
    var fieldIsCurrent: Bool { scene?.field.typed == typed }
    var settled: Bool { scene?.searching == false && fieldIsCurrent }
    var isDelivering: Bool { writing || scene?.citation?.writing == true }
    var canRestartForUpdate: Bool {
        !isDelivering && !libraryComing && !openingNow && (request == nil || settled) && citation.isEmpty
            && scene?.marked == nil && (window?.field.stringValue.isEmpty ?? true)
    }
    private var writing = false
    var handingOver: Bool { writing }
    private var destinationDocument: DocumentIdentity?

    struct DocumentIdentity: Equatable {
        let file: URL?
        let title: String?

        static func read(_ app: NSRunningApplication) -> Self {
            let file = AccessibilityWindow.reportedDocument(app)
            return Self(file: file, title: file == nil ? AccessibilityWindow.title(app) : nil)
        }
    }
    private var request: PickerOpenRequest?
    private var typed: UInt64 = 0
    private var assigned: UInt64?
    var searchScreenOnOpen = false
    var reviewAnchors: [ReviewAnchor: CGRect] = [:]
    var visibleRows: [UInt64] = []
    @Published var numbering = false
    @Published var referencesExpanded = false
    @Published var focusFooter = 0
    @Published var moveToken = 0
    private var capture: PickerTouch?
    private var openingSelection: String?
    private var textTarget: AccessibilityWindow.TextDestination?
    private var received = Set<DeliveryId>()
    private var drags: [String: AsyncStream<PickerDragResult>.Continuation] = [:]
    private var opening: Task<Void, Never>?
    private var openingNow = false
    private var reopened = false
    private var listener: Task<Void, Never>?
    private(set) var openingGeneration: UInt64 = 0
    private(set) var dismissal: Task<Void, Never>?
    private var queuedPress: QueuedPress?
    private let writeCitation: ((PickerHandOver) -> UInt32)?
    private static let run = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()

    init(engine: EngineClient, file: URL? = nil, writeCitation: ((PickerHandOver) -> UInt32)? = nil) {
        self.engine = engine
        self.file = file
        self.writeCitation = writeCitation
        listener = Task { [weak self] in
            for await event in engine.pickerChanges.stream {
                guard let self else { break }
                await self.opening?.value
                switch event {
                case let .scene(next) where next.opening == self.catalog?.revision:
                    guard self.scene.map({ $0.number < next.number }) ?? true else { continue }
                    if let set = next.field.set, set.id != self.assigned, set.after == self.typed,
                       self.window?.composing == false {
                        self.assigned = set.id
                        self.window?.assign(set.text, selected: set.selected)
                    }
                    // The demo has its own presentation magnification.
                    if self.writeCitation == nil, self.textSize != next.textSize { self.textSize = next.textSize }
                    self.scene = next
                    if self.referencesExpanded, next.panel == nil, self.citation.isEmpty {
                        self.referencesExpanded = false
                    }
                    self.window?.draw(next)
                    if let offer = next.says.first, offer.kind == .offer, self.window?.isVisible == true {
                        self.press(.shown(say: offer.id), on: next)
                    }
                    if self.searchScreenOnOpen {
                        guard !next.searching else { continue }
                        self.searchScreenOnOpen = false
                        self.capture = nil
                        if self.typed == 0, self.window?.composing == false, self.window?.isVisible == true,
                           let action = next.buttons.first(where: { $0.id == "cmd-SearchFromScreen" && $0.off == nil }) {
                            self.press(.button(id: action.id, on: nil), on: next)
                        }
                    } else if let fact = self.capture {
                        self.capture = nil
                        if self.typed == 0, self.window?.composing == false {
                            self.press(fact, on: next)
                        }
                    }
                case let .task(task) where task.opening == self.catalog?.revision:
                    if self.received.insert(task.id).inserted { await self.perform(task) }
                default: break
                }
            }
        }
    }

    func applySettings(_ settings: SettingsResult) {
        historyEnabled = settings.preferences.recentCitations
        smallSurprises = settings.preferences.smallSurprises
        appearance = settings.preferences.appearance
        pickerPlacement = settings.preferences.pickerPlacement
        pickerSize = settings.preferences.pickerSize
        textSize = settings.preferences.textSize
        homeShortcuts = settings.homeShortcuts
    }

    func open(app: NSRunningApplication?, name: String?, choose: PickerChoose? = nil,
              practice: PickerPracticeOpenRequest? = nil, reload: Bool = false, writer: String? = nil, editor: String? = nil) {
        let destination = practice == nil && editor == nil ? app : nil
        let pid = destination?.processIdentifier ?? 0
        let focus = !reload && pid != 0 ? ibis_native_opening_focus(pid) : 0
        openingGeneration += 1
        referencesExpanded = false
        queuedPress = nil
        scene = nil
        catalog = nil
        typed = 0
        assigned = nil
        searchScreenOnOpen = false
        capture = nil
        openingSelection = nil
        if !reload {
            reopened = false
            textTarget = nil
            destinationDocument = nil
        }
        if !reload, choose == nil, editor == nil, practice == nil, NSApp.isActive,
           let reader = (NSApp.keyWindow as? PreviewNativeWindow)?.reader,
           let page = reader.pickerPage {
            capture = .page(page: page)
        }
        for value in drags.values { value.finish() }
        drags.removeAll()
        received.removeAll()
        let generation = openingGeneration
        let previous = dismissal
        openingNow = true
        opening = Task {
            defer { if generation == openingGeneration { openingNow = false } }
            await previous?.value
            guard generation == openingGeneration else { return }
            var offer: PickerDocument? = reload ? request?.presentation?.document : nil
            var identity = reload ? request?.identity : nil
            var site = reload ? request?.site : nil
            var written = reload ? request?.presentation?.text : nil
            var canRead = false
            if !reload, let app = destination?.bundleIdentifier {
                var bytes = [UInt8](repeating: 0, count: 64)
                let length = ibis_native_capture_identity(pid, &bytes, bytes.count)
                identity = length > 0 ? String(decoding: bytes.prefix(length), as: UTF8.self) : nil
                let choice = try? await engine.requestPickerCapturePolicy(PickerCapturePolicyRequest(app: app, identity: identity))
                guard generation == openingGeneration, let window, window.pickerIsOpen else { return }
                canRead = choice?.enabled == true
                if canRead, let destination {
                    destinationDocument = .read(destination)
                }
                let policy: IbisCaptureChoice = switch choice {
                case .none: IbisCaptureUnavailable
                case .some(let value) where !value.enabled: IbisCaptureOff
                case .some(let value): switch value.preference {
                    case .copyOnly: IbisCaptureCopyOnly
                    case .paste: IbisCapturePaste
                    case .none: IbisCaptureDefault
                }
                }
                let captured = withUtf8(app) { id in
                    withUtf8(identity) { key in ibis_native_capture(window.windowNumber, pid, focus, id, key, policy) }
                }
                var text = [UInt8](repeating: 0, count: 1024)
                let count = ibis_native_take_text(0, &text, text.count)
                let selected = String(decoding: text.prefix(count), as: UTF8.self)
                let link = ibis_native_take_text(1, &text, text.count)
                if canRead, typed == 0, !searchScreenOnOpen, !window.changedTarget,
                   app.lowercased() == "org.zotero.zotero", let destination {
                    let titles = AccessibilityWindow.zoteroRows(destination)
                    capture = titles.isEmpty ? .manager(previous: true, zotero: .available) : .zoteroRows(titles: titles)
                } else if typed == 0, count > 0 {
                    capture = .selected(text: selected)
                    openingSelection = selected
                } else if link > 0, choice?.enabled == true {
                    capture = .browser(url: String(decoding: text.prefix(link), as: UTF8.self))
                }
                let kind = ibis_native_take_text(2, &text, text.count)
                written = TextKind(rawValue: String(decoding: text.prefix(kind), as: UTF8.self))
                site = captured.data.map { String(decoding: UnsafeBufferPointer(start: $0, count: captured.len), as: UTF8.self) }
            }
            let decision: DeliveryEffect = window?.changedTarget == true ? .copied(reason: .targetChanged)
                // The Demo's own paper takes the citation itself, so no app has to be found behind it.
                : pid == 0 ? (writeCitation == nil ? .copied(reason: .noTarget) : .pasteSent) : NativeDelivery.decision(expected: pid, enabled: true)
            if !reload, let destination, editor == nil, choose == nil, practice == nil {
                if destination.bundleIdentifier?.lowercased() == "com.microsoft.word" {
                    capture = nil
                    openingSelection = nil
                    offer = await window?.word?.offer() ?? .unavailable
                    guard generation == openingGeneration, window?.pickerIsOpen == true else { return }
                } else if writer == nil, destination.bundleIdentifier?.lowercased() != "org.libreoffice.script",
                          canRead, decision == .pasteSent, site == nil {
                    (textTarget, offer) = AccessibilityWindow.TextDestination.capture(destination)
                    if offer == nil, case let .selected(text) = capture,
                       text.contains("@") || text.contains("\\cite") { offer = .unavailable }
                }
            }
            let manuscript = historyEnabled && canRead && capture == nil && writer == nil && site == nil
                && typed == 0 ? destinationDocument?.file?.absoluteString : nil
            login?.refresh()
            let presentation = PickerPresentation(copy: decision.copyReason, copyFile: true, crashReport: report?.written, document: offer,
                foregroundDocument: manuscript, hasPreviousZotero: nil, offerLogin: login?.status == .off,
                pasteReady: decision == .pasteSent, shareFile: true, targetName: name, text: written, updateReady: readyVersion?(),
                wordPane: nil, zoteroPresence: nil)
            let document = historyEnabled ? destination.flatMap(AccessibilityWindow.reportedDocument).map(AccessibilityWindow.historyDocument) : nil
            let ask = PickerOpenRequest(app: destination?.bundleIdentifier ?? window?.pinned?.app,
                appRun: editor == nil ? Self.run : nil, choose: choose, editor: editor,
                file: practice == nil && editor == nil ? file?.path : nil, historyDocument: document, identity: identity,
                language: PickerWords.language, practice: practice, presentation: practice == nil && editor == nil ? presentation : nil,
                reload: reload, resume: editor == nil && practice == nil && choose == nil, site: site, summoned: !reload, vault: nil, writerToken: writer)
            request = ask
            await window?.present()
            guard generation == openingGeneration else { return }
            do {
                let result = try await engine.open(ask)
                guard generation == openingGeneration else { return }
                catalog = result
                if practice != nil { practiceProgress?(.opened) }
                if result.libraries.first?.condition == .loading {
                    Task {
                        let loaded = try? await engine.libraryChange(revision: result.revision)
                        if generation == openingGeneration, let loaded { catalog = loaded }
                    }
                }
            } catch { window?.refuse(pickerError(error)) }
        }
        dismissal = opening
    }

    func reload() {
        open(app: window?.target, name: request?.presentation?.targetName, choose: request?.choose,
             practice: request?.practice, reload: true, editor: editor)
        if let text = window?.field.stringValue, !text.isEmpty { type(text) }
    }

    func useSavedLibrary() { file = nil; if window?.isVisible == true { reload() } }
    func reportLibraryChoice(_ libraries: LibrarySources) {
        if let message = libraries.replacementProblem { window?.refuse(message) }
    }

    private func enqueue(_ press: QueuedPress? = nil, _ input: @escaping @MainActor (UInt64) async throws -> Void) {
        queuedPress = press
        let generation = openingGeneration
        let previous = dismissal
        dismissal = Task {
            await previous?.value
            if queuedPress === press { queuedPress = nil }
            guard generation == openingGeneration, let revision = catalog?.revision else { return }
            do { try await input(revision) }
            catch {
                // The engine restarted under the open picker. Open it again once, with its text and draft.
                if let link = error as? LinkError, link == .changed || link == .disconnected, !reopened,
                   window?.isVisible == true, editor == nil, let request, request.practice == nil, request.choose == nil {
                    reopened = true
                    reload()
                } else { window?.refuse(pickerError(error)) }
            }
        }
    }

    func type(_ text: String) {
        if referencesExpanded { referencesExpanded = false }
        if window?.field.stringValue != text { window?.assign(text, selected: false) }
        typed += 1
        enqueue { [weak self, typed, engine] revision in
            if self?.request?.practice != nil, !text.isEmpty { self?.practiceProgress?(.typed) }
            try await engine.pickerInput(PickerTypedMethod.self, PickerTyped(number: typed, opening: revision, text: text))
        }
    }

    // Capture both clipboard guards at key-down, even when a menu is still filtering.
    func clipboardGuard(button: Bool) -> UInt64? {
        // Practice stays inside Ibis. Without a pasteboard, no press can grant a copy.
        let board: NSPasteboard? = practiceDestination == nil ? .general : nil
        if button, board != nil { ibis_native_pressed() }
        return board.map { UInt64($0.changeCount) }
    }

    func press(_ what: PickerTouch, on drawing: PickerScene) {
        let count: UInt64?
        if case let .button(id, _) = what {
            // A pending filter makes the list stale, but navigation still works.
            if id != "escape", !drawing.footer.contains(id), window?.acceptsMenuChoice(drawing) == false { return }
            count = clipboardGuard(button: true)
        } else {
            count = clipboardGuard(button: false)
        }
        send(PickerPress(clipboardGuard: count, opening: drawing.opening, scene: drawing.number, what: what))
    }

    /// Whether macOS showed its own question. After a "no" only System Settings can change it.
    private func asksForWord() async -> Bool {
        guard let target = window?.target, target.bundleIdentifier?.lowercased() == "com.microsoft.word" else { return false }
        return await WordReader.ask(target.processIdentifier)
    }

    // Each edit carries the whole field. Replaying every intermediate value can
    // evict the scene the final edit and Done refer to from the engine's history.
    private final class QueuedPress {
        var value: PickerPress

        init(_ value: PickerPress) { self.value = value }

        func replaceText(with next: PickerPress) -> Bool {
            guard value.opening == next.opening, value.scene == next.scene,
                  case let .details(control, _, _, reference) = value.what,
                  control == .locatorValue || control == .prefix || control == .suffix,
                  case let .details(field, _, _, index) = next.what,
                  field == control, index == reference else { return false }
            value = next
            return true
        }
    }

    func send(_ press: PickerPress) {
        if queuedPress?.replaceText(with: press) == true { return }
        let pending = QueuedPress(press)
        let save = Save()
        enqueue(pending) { [engine] revision in
            let press = pending.value
            if press.opening == revision { try await engine.pickerInput(PickerPressMethod.self, press) }
            save.end()
        }
    }

    func click(_ id: String, in scene: PickerScene, on: PickerSpot? = nil) {
        press(.button(id: id, on: on), on: scene)
        press(.used(button: id, mouse: true), on: scene)
    }

    func key(for command: PickerActionId) -> PickerActionKey? {
        PickerActionKey(scene?.buttons.first { $0.id == command.rawValue }?.keys.first)
    }

    func canRun(_ command: PickerActionId) -> Bool {
        scene?.buttons.contains { $0.id == command.rawValue && $0.off == nil } == true
    }

    func run(_ command: PickerActionId) {
        if let scene, canRun(command) { press(.button(id: command.rawValue, on: nil), on: scene) }
    }

    func citationDrag(_ drawing: PickerScene, row: UInt64? = nil, file: Bool = false) -> NSItemProvider {
        let provider = NSItemProvider()
        guard drawing.opening == scene?.opening, drawing.number == scene?.number, settled,
              drawing.panel == nil, drawing.citation?.replaces == nil, editor == nil, practiceDestination == nil,
              row != nil || drawing.main != nil else { return provider }
        let key = UUID().uuidString
        let (stream, send) = AsyncStream.makeStream(of: PickerDragResult.self)
        drags[key] = send
        let content = Task {
            for await result in stream { return result }
            throw LinkError.changed
        }
        Task { [weak self] in
            try? await Task.sleep(for: .seconds(8))
            self?.drags.removeValue(forKey: key)?.finish()
            send.finish()
        }
        let types: [UTType] = file ? [.fileURL] : [.utf8PlainText, .html, .rtf]
        for type in types {
            provider.registerDataRepresentation(forTypeIdentifier: type.identifier, visibility: .all) { done in
                Task {
                    do {
                        let result = try await content.value
                        let value = switch type {
                        case .fileURL: result.fileUri
                        case .html: result.html
                        case .rtf: result.rtf
                        default: result.text
                        }
                        guard let value else { throw CocoaError(.fileReadUnknown) }
                        done(Data(value.utf8), nil)
                    } catch { done(nil, error) }
                }
                return nil
            }
        }
        if file, let row { press(.dragFile(provider: key, row: row), on: drawing) }
        else { press(.drag(provider: key, row: row), on: drawing) }
        return provider
    }

    private func perform(_ news: PickerTaskNews) async {
        func run(_ action: (() -> Void)?) -> PickerOutcome {
            guard let action else { return .failed }
            action()
            return .done
        }
        var outcome = PickerOutcome.done
        switch news.task {
        case let .deliver(delivery):
            let generation = openingGeneration
            writing = true
            defer { writing = false }
            let result = await deliver(delivery, guardCount: news.clipboardGuard)
            outcome = .delivered(effect: result.0, word: result.1)
            // Report this delivery even if the picker has reopened during the paste.
            guard generation == openingGeneration else { break }
            switch result.0 {
            case .pasteSent, .copied, .wordInserted:
                if delivery.reopen { window?.makeKeyAndOrderFront(nil) } else { window?.dismiss(forDelivery: true) }
            default: window?.makeKeyAndOrderFront(nil)
            }
        case let .drag(content, provider):
            if let stream = drags.removeValue(forKey: provider) {
                stream.yield(content)
                stream.finish()
            } else { outcome = .failed }
        case let .copy(html, rtf, text):
            if let count = news.clipboardGuard, count == UInt64(NSPasteboard.general.changeCount),
               window?.isVisible == true || editor != nil {
                let token = ibis_native_begin(editor == nil)
                let receipt = withUtf8(text) { text in
                    withUtf8(html) { html in
                        withUtf8(rtf) { rtf in
                            token != 0 && count == UInt64(NSPasteboard.general.changeCount)
                                && ibis_native_write(token, text, html, rtf, false, false) != 0
                        }
                    }
                }
                if !receipt { outcome = .failed }
            } else { outcome = .failed }
        case .reload:
            reload()
            await opening?.value
            if catalog == nil { outcome = .failed }
        case .resetPosition: outcome = run(window.map { panel in { panel.place(reset: true) } })
        case .away:
            // Writer's add-on finds its own document, and the place the cursor had.
            guard let window, window.isVisible, !window.composing else { outcome = .failed; break }
            window.orderOut(nil)
            if let target = window.target, !target.isTerminated {
                target.activate()
                for _ in 0..<25 where !target.isActive { try? await Task.sleep(for: .milliseconds(20)) }
            }
        case .back: outcome = run(window.map { panel in { panel.makeKeyAndOrderFront(nil) } })
        case .close: outcome = run(window.map { panel in { panel.dismiss(forDelivery: true) } })
        case .chooseLibrary: outcome = run(window.map { panel in { panel.chooseLibrary(nil) } })
        case let .saveFile(name, replace, title):
            let dialog = NSSavePanel()
            let confirmation = SaveConfirmation(replace: replace)
            dialog.delegate = confirmation
            dialog.title = title
            dialog.nameFieldStringValue = name
            guard let window, window.isVisible else { outcome = .failed; break }
            let response = await dialog.beginSheetModal(for: window)
            withExtendedLifetime(confirmation) { dialog.delegate = nil }
            guard news.opening == scene?.opening else { outcome = .failed; break }
            outcome = .chosen(path: response == .OK ? dialog.url?.path : nil)
        case let .chooseFile(extensions, title):
            let dialog = NSOpenPanel()
            dialog.title = title
            dialog.allowedContentTypes = UTType.fileTypes(for: extensions)
            guard let window, window.isVisible else { outcome = .failed; break }
            let response = await dialog.beginSheetModal(for: window)
            guard news.opening == scene?.opening else { outcome = .failed; break }
            outcome = .chosen(path: response == .OK ? dialog.url?.path : nil)
        case .help:
            if window?.showShortcuts() != true { outcome = .failed }
        case .locateLibrary:
            guard let window, let path = catalog?.libraries.first(where: { $0.condition == .missing })?.file else {
                outcome = .failed
                break
            }
            window.chooseLibrary(URL(fileURLWithPath: path))
        case .useOwnLibrary:
            if practiceDestination == nil || useOwnLibrary?() != true { outcome = .failed }
        case .enableLogin:
            guard let login else { outcome = .failed; break }
            login.setEnabled(true)
            for _ in 0..<4 where login.status == .off && !login.refused {
                try? await Task.sleep(for: .milliseconds(250))
            }
            if login.status == .needsApproval { login.openSystemSettings() }
            if login.status != .on { outcome = .failed }
        case let .restartUpdate(version):
            if await restartUpdate?(version) != true { outcome = .failed }
        case let .copyCrashReport(written):
            guard let report, report.written == written, window?.isVisible == true,
                  CrashReports.copy(report, guardCount: news.clipboardGuard) else { outcome = .failed; break }
        case .settings(nil): outcome = run(window?.openSettings)
        case .home("added-by-ai"): outcome = run(window?.reviewAdditions)
        case .home("library"): outcome = run(window?.openHome.map { open in { open([]) } })
        case .home("cited-since-opening"): outcome = run(showCited)
        case .home("check-library"): outcome = run(checkLibrary)
        case .home("add-reference"): outcome = run(addReference)
        case let .word(change, command, format):
            guard let window, window.isVisible, !window.changedTarget, !window.suspended,
                  let target = window.target, let destination = window.word else { outcome = .failed; break }
            // Resigning key while handing the document to Word must not
            // dismiss the opening or invalidate its target before the reply.
            writing = true
            defer { writing = false }
            let generation = openingGeneration
            window.orderOut(nil)
            target.activate()
            for _ in 0..<25 where !target.isActive { try? await Task.sleep(for: .milliseconds(20)) }
            guard generation == openingGeneration, !window.changedTarget, destination.active != nil else {
                NoticeHUD.shared.show(SettingsDeclaration.text("picker-word-not-done"))
                outcome = .failed
                break
            }
            outcome = await WordPane.shared.document(command, change: change, format: format, destination: destination) ? .done : .failed
        case .checkDocument:
            let dialog = NSOpenPanel()
            dialog.allowedContentTypes = UTType.fileTypes(for: catalog?.documentExtensions ?? [])
            guard let window, window.isVisible, let checkDocument,
                  await dialog.beginSheetModal(for: window) == .OK, let path = dialog.url,
                  news.opening == scene?.opening else { outcome = .failed; break }
            checkDocument(path)
        case .capture(.selection):
            if let openingSelection, window?.changedTarget == false, window?.isVisible == true {
                outcome = .text(text: openingSelection)
            } else { outcome = .failed }
        case .capture(.photo):
            guard let window, window.isVisible else { outcome = .failed; break }
            let dialog = NSOpenPanel()
            dialog.allowedContentTypes = [.image]
            guard await dialog.beginSheetModal(for: window) == .OK else { break }
            guard let url = dialog.url, let image = try? await ScreenText.loadPhoto(url),
                  let lines = try? await ScreenText.read(image), !lines.isEmpty,
                  news.opening == scene?.opening, window.isVisible else { outcome = .failed; break }
            await PagePhoto.review(image, text: lines.joined(separator: "\n"), in: window) { quote in
                guard news.opening == self.scene?.opening else { return false }
                let board = NSPasteboard.general
                board.clearContents()
                return board.setString(quote, forType: .string)
            }
        case .capture(.screen), .capture(.screenshot):
            guard let window, window.isVisible else { outcome = .failed; break }
            do {
                let lines: [String]
                if case .capture(.screenshot) = news.task {
                    lines = try await ScreenText.screenshot(guardCount: news.clipboardGuard)
                } else {
                    guard ScreenSnip.canCapture else { outcome = .failed; break }
                    window.snipping = true
                    defer { window.snipping = false }
                    guard let image = try await ScreenSnip().capture() else { break }
                    lines = try await ScreenText.read(image)
                }
                guard news.opening == scene?.opening, window.isVisible else { outcome = .failed; break }
                outcome = .text(text: lines.joined(separator: "\n"))
            } catch { outcome = .failed }
        case .capture(.clipboard), .capture(.clipboardMatch):
            let board = NSPasteboard.general
            if let guardCount = news.clipboardGuard, guardCount == UInt64(board.changeCount),
               let text = board.string(forType: .string), !text.isEmpty, guardCount == UInt64(board.changeCount) {
                outcome = .text(text: text)
            } else { outcome = .failed }
        case let .share(works):
            if window?.isVisible != true || window?.shareDraft?(works.map(\.item)) != true { outcome = .failed }
        case let .chosen(works):
            guard !works.isEmpty, let window, let open = window.openHome else { outcome = .failed; break }
            window.dismiss(forDelivery: true)
            open(works.map(\.item))
        case let .practiceComplete(text, items):
            if practiceDestination != nil, !items.isEmpty, practiceCompleted?(text, items) == true {
                practiceProgress?(.submitted)
            } else { outcome = .failed }
        case let .quickLook(files, _, _):
            if window?.showQuickLook(files) != true { outcome = .failed }
        case let .read(attachment, item, printed, words):
            guard let scene, let read = window?.openReader, window?.isVisible == true else { outcome = .failed; break }
            read(PreviewOpenRequest(target: .item(attachment: attachment, item: .id(value: item)),
                                    printed: printed, words: words, peek: scene.number))
        case let .copyFile(uri), let .shareFile(uri):
            guard let window, window.isVisible, let url = URL(string: uri), url.isFileURL,
                  FileManager.default.isReadableFile(atPath: url.path) else { outcome = .failed; break }
            if case .copyFile = news.task {
                if news.clipboardGuard != UInt64(NSPasteboard.general.changeCount) || !FileSharingPicker.copy(url) {
                    outcome = .failed
                }
            } else {
                let offered = window.sharing.show([url], relativeTo: window.field.bounds, of: window.field) {
                    NoticeHUD.shared.show(PickerWords.text(.requestFailed))
                }
                if !offered { outcome = .failed }
            }
        case .restart:
            guard let window, window.isVisible, settled, window.field.stringValue.isEmpty, !window.composing,
                  citation.isEmpty, !isDelivering, ScreenSnip.relaunch() else { outcome = .failed; break }
        case .permission(.paste): PermissionHelper.shared.show()
        case let .permission(permission):
            if permission == .screenRecording { ScreenSnip.requestAccessOnce() }
            if permission == .automation, await asksForWord() { break }
            let pane = switch permission {
            case .automation: "Privacy_Automation"
            case .files: "Privacy_FilesAndFolders"
            case .screenRecording: "Privacy_ScreenCapture"
            default: ""
            }
            if pane.isEmpty || !NSWorkspace.shared.open(URL(string: "x-apple.systempreferences:com.apple.preference.security?\(pane)")!) {
                outcome = .failed
            }
        case let .reveal(uri):
            guard let url = URL(string: uri), url.isFileURL, FileManager.default.fileExists(atPath: url.path),
                  NSWorkspace.shared.selectFile(url.path, inFileViewerRootedAtPath: "") else {
                outcome = .failed
                break
            }
        case let .open(page, uri):
            if var target = URLComponents(string: uri), ["https", "http", "file", "zotero", "x-bdsk"].contains(target.scheme ?? "") {
                if target.scheme == "file", let page { target.fragment = "page=\(page)" }
                if target.url.map({ NSWorkspace.shared.open($0) }) != true { outcome = .failed }
            } else { outcome = .failed }
        default: outcome = .failed
        }
        do {
            try await engine.pickerInput(PickerDoneMethod.self, PickerDone(id: news.id, outcome: outcome))
            if case let .delivered(effect, _) = outcome {
                switch effect {
                case .pasteSent, .copied, .wordInserted: didDeliver?()
                default: break
                }
            }
        } catch { window?.refuse(pickerError(error)) }
    }

    private func deliver(_ grant: PickerHandOver, guardCount: UInt64?) async -> (DeliveryEffect, WordInsertion?) {
        let generation = openingGeneration
        guard let window, window.isVisible, !window.composing, grant.before == nil else { return (.stopped, nil) }
        if let writeCitation, window.word == nil {
            guard writeCitation(grant) != 0 else { return (.writeFailed, nil) }
            return (grant.action == .paste ? .pasteSent : .copied(reason: nil), nil)
        }
        if writeCitation != nil && grant.word == nil { return (.stopped, nil) }
        let target = window.target
        let destination = window.word
        let paste = grant.action == .paste
        guard grant.action != .sendToEditor else { return (.stopped, nil) }
        if paste || grant.word != nil {
            guard let target, !target.isTerminated, !window.changedTarget, !window.suspended else { return (.stopped, nil) }
            window.orderOut(nil)
            target.activate()
            for _ in 0..<25 where !target.isActive { try? await Task.sleep(for: .milliseconds(20)) }
            guard generation == openingGeneration, target.isActive, !window.changedTarget else { return (.stopped, nil) }
            if grant.word == nil, let destinationDocument, destinationDocument != .read(target) {
                return (.stopped, nil)
            }
        }
        if let over = grant.over {
            guard paste, let textTarget, grant.word == nil else { return (.stopped, nil) }
            return (textTarget.replace(over, with: grant.text), nil)
        }
        if let word = grant.word {
            guard let destination else { return (.stopped, nil) }
            return await engine.insertCitation(word, into: destination)
        }
        guard guardCount == UInt64(NSPasteboard.general.changeCount) else { return (.stopped, nil) }
        let token = ibis_native_begin(true)
        guard token != 0, guardCount == UInt64(NSPasteboard.general.changeCount) else { return (.stopped, nil) }
        let receipt = withUtf8(grant.text) { text in
            withUtf8(grant.html) { html in
                withUtf8(grant.rtf) { rtf in ibis_native_write(token, text, html, rtf, paste, grant.giveBack) }
            }
        }
        guard receipt != 0 else { return (.writeFailed, nil) }
        guard paste else { return (.copied(reason: nil), nil) }
        let effect = await engine.pasteCitation(receipt)
        guard effect == .pasteSent else { return (effect, nil) }
        return (await Self.waitForPaste(current: { ibis_native_copy_current(receipt) }), nil)
    }

    // Posting Command-V can finish before the destination asks for the
    // citation. Keep subsequent picker writes behind this receipt.
    static func waitForPaste(current: () -> Bool, wait: () async throws -> Void = {
        try await Task.sleep(for: .seconds(1))
    }) async -> DeliveryEffect {
        guard current() else { return .unknown(uncertainty: .noAnswer) }
        do { try await wait() } catch { return .unknown(uncertainty: .noAnswer) }
        return current() ? .pasteSent : .unknown(uncertainty: .noAnswer)
    }
}
