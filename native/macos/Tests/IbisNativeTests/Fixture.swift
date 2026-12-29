import AppKit
import Darwin
import Foundation
import XCTest
@testable import IbisNative

/// Every test gets a daemon namespace and invented data inside the build directory.
final class Fixture {
    let binary: URL
    let root: URL
    let library: URL
    let configuration: URL
    private var daemon: Int32?

    init() throws {
        let package = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        guard let cli = ProcessInfo.processInfo.environment["IBIS_TEST_CLI"] else {
            throw XCTSkip("Run scripts/native-macos.sh test to supply the test engine.")
        }
        binary = URL(fileURLWithPath: cli)
        root = package.appendingPathComponent(".build/Fixtures/\(UUID().uuidString)")
        library = root.appendingPathComponent("Invented.csljson")
        configuration = root.appendingPathComponent("Config")
        try FileManager.default.createDirectory(at: configuration, withIntermediateDirectories: true)
        try Data().write(to: configuration.appendingPathComponent(".ibis-test-profile"), options: .withoutOverwriting)
        try Data(Self.records.utf8).write(to: library)
        // Tests never look anything up online; the engine starts offline, as a person
        // who turned online lookups off would see it, whatever the shell that runs them says.
        setenv("IBIS_TEST_PROFILE", "1", 1)
    }

    deinit {
        stop()
        try? FileManager.default.removeItem(at: root)
    }

    /// The environment that keeps a child command on this fixture's settings, never the machine's.
    var sealed: [String: String] { ["IBIS_CONFIG_DIR": configuration.path, "IBIS_TEST_PROFILE": "1"] }

    /// An empty .bib that can take new references.
    func shelf() throws -> URL {
        let file = root.appendingPathComponent("Invented shelf.bib")
        try Data().write(to: file)
        return file
    }

    func client(binary: URL? = nil) -> EngineClient {
        EngineClient(binary: binary ?? self.binary, configuration: configuration)
    }

    var opening: PickerOpenRequest { request(for: library) }

    func request(for library: URL) -> PickerOpenRequest {
        PickerOpenRequest(app: "com.apple.TextEdit", appRun: nil, choose: nil, editor: nil, file: library.path, historyDocument: nil, identity: nil, language: .enUS, practice: nil,
                          presentation: nil, reload: nil, resume: nil, site: nil, summoned: nil, writerToken: nil)
    }

    var settings: URL {
        configuration.appendingPathComponent("com.ibiscite.ibis.native/settings.json")
    }

    /// The warm engine's process, started if none runs.
    @discardableResult
    func identifyDaemon(binary: URL? = nil) throws -> Int32 {
        let output = Pipe()
        let process = Process()
        process.executableURL = binary ?? self.binary
        process.arguments = ["__daemon_status"]
        process.environment = ProcessInfo.processInfo.environment.merging(["IBIS_CONFIG_DIR": configuration.path]) { $1 }
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        try process.run()
        let data = output.fileHandleForReading.readDataToEndOfFile()
        process.waitUntilExit()
        guard process.terminationStatus == 0,
              let status = try JSONSerialization.jsonObject(with: data) as? [String: Any],
              let pid = (status["pid"] as? NSNumber)?.int32Value else { throw LinkError.noEngine }
        daemon = pid
        return pid
    }

    /// The engine is detached. Observe its exit before signalling it so even
    /// an immediate exit wakes the test.
    func stop(signal: Int32 = SIGTERM) {
        guard let daemon else { return }
        self.daemon = nil
        let exited = DispatchSemaphore(value: 0)
        let source = DispatchSource.makeProcessSource(identifier: daemon, eventMask: .exit, queue: .global())
        source.setEventHandler { exited.signal() }
        source.setRegistrationHandler {
            if kill(daemon, signal) != 0 { exited.signal() }
        }
        source.activate()
        defer { source.cancel() }
        XCTAssertEqual(exited.wait(timeout: .now() + 10), .success, "Daemon \(daemon) did not exit")
    }

    private static let records = """
    [
      {
        "id": "invented-lanterns", "citation-key": "vale2024lanterns", "type": "article-journal",
        "title": "Invented lanterns of North Quay", "author": [{"family": "Vale", "given": "Mira"}],
        "issued": {"date-parts": [[2024]]}, "container-title": "Journal of Imaginary Cities", "page": "1–24",
        "date-added": "2024-01-05"
      },
      {
        "id": "invented-bridges", "citation-key": "fen2023bridges", "type": "article-journal",
        "title": "Invented bridges and their shadows", "author": [{"family": "Fen", "given": "Tavi"}],
        "issued": {"date-parts": [[2023]]}, "container-title": "Journal of Imaginary Cities",
        "date-added": "2023-01-05"
      }
    ]
    """
}

@MainActor
extension EngineClient {
    func draw(in opening: UInt64, after: UInt64? = nil,
              until ready: (PickerScene) -> Bool = { !$0.searching }) async throws -> PickerScene {
        for await event in pickerChanges.stream {
            if case let .scene(scene) = event, scene.opening == opening,
               after.map({ scene.number > $0 }) ?? true, ready(scene) { return scene }
            if case let .task(task) = event, task.opening == opening {
                XCTFail("Unexpected task while waiting for the next drawing")
                break
            }
        }
        throw LinkError.changed
    }

    func find(_ query: String, in opening: UInt64, number: UInt64 = 1) async throws -> PickerScene {
        try await pickerInput(PickerTypedMethod.self, .init(number: number, opening: opening, text: query))
        return try await draw(in: opening) { $0.field.typed == number && !$0.searching && $0.citation?.writing != true }
    }

    func press(_ id: String, in scene: PickerScene, on spot: PickerSpot? = nil) async throws {
        try await pickerInput(PickerPressMethod.self, .init(clipboardGuard: 7, opening: scene.opening,
                                                            scene: scene.number, what: .button(id: id, on: spot)))
    }

    func nextTask(in opening: UInt64) async throws -> PickerTaskNews {
        for await event in pickerChanges.stream {
            if case let .task(news) = event, news.opening == opening { return news }
        }
        throw LinkError.changed
    }

    // The test supplies an invented receipt. No native clipboard operation.
    func confirmCopy(in scene: PickerScene) async throws {
        try await press("copy", in: scene)
        for await event in pickerChanges.stream {
            guard case let .task(news) = event, news.opening == scene.opening else { continue }
            guard case let .deliver(grant) = news.task else { throw LinkError.changed }
            XCTAssertEqual(news.clipboardGuard, 7)
            XCTAssertEqual(grant.action, .copy)
            XCTAssertEqual(grant.text, scene.citation?.text)
            try await pickerInput(PickerDoneMethod.self, .init(id: news.id, outcome: .delivered(effect: .copied(reason: nil), word: nil)))
            return
        }
        throw LinkError.changed
    }
}

/// Evaluate the diagnostic on the caller's actor immediately after the last failed poll.
func eventually(details: @autoclosure () -> String = "", observed: @autoclosure () -> String? = nil,
                _ condition: () -> Bool,
                file: StaticString = #filePath, line: UInt = #line,
                isolation: isolated (any Actor)? = #isolation) async throws {
    let deadline = ContinuousClock.now + .seconds(10)
    while !condition() {
        guard ContinuousClock.now < deadline else {
            let description = details()
            var message = description.isEmpty ? "Timed out waiting for the expected state." : description
            if let state = observed() { message += "\nLast observed state: \(state)" }
            XCTFail(message, file: file, line: line)
            throw CancellationError()
        }
        try await Task.sleep(for: .milliseconds(10))
    }
}

@MainActor
extension NSWindow {
    var focusSnapshot: String {
        let key = NSApp.keyWindow.map { "\(type(of: $0))(number: \($0.windowNumber))" } ?? "nil"
        let responder = firstResponder.map { responder in
            let view = responder as? NSView
            let identifier = view?.identifier?.rawValue ?? view?.accessibilityIdentifier()
            let name = identifier.flatMap { $0.isEmpty ? nil : $0 } ?? "nil"
            return "\(type(of: responder))(identifier: \(name))"
        } ?? "nil"
        return "appActive=\(NSApp.isActive), keyWindow=\(key), windowNumber=\(windowNumber), "
            + "isKeyWindow=\(isKeyWindow), firstResponder=\(responder)"
    }
}

@MainActor
extension CitationWindow {
    /// Where keys go and what search holds, in one line.
    var keyboardState: String {
        let editor = field.currentEditor()
        let selection = editor.map { "\($0.selectedRange.location)+\($0.selectedRange.length)" } ?? "none"
        return "responder=\(firstResponder.map { "\(type(of: $0))" } ?? "nil"), "
            + "searchFocus=\(editor != nil), query=\(field.stringValue.debugDescription), "
            + "editor=\((editor?.string).debugDescription), selection=\(selection)"
    }

    /// Everything that decides where the next key goes.
    var keyboardSnapshot: String {
        focusSnapshot + ", " + keyboardState + ", pickerOpen=\(pickerIsOpen), settled=\(store.settled), "
            + "opening=\(store.catalog == nil), editing=\(store.scene?.panel != nil)"
    }

    /// Waits for one named focus transition. An expired wait reports the window, responder,
    /// picker state and the recent focus trail.
    func waitForFocus(_ transition: String, file: StaticString = #filePath, line: UInt = #line,
                      _ condition: () -> Bool) async throws {
        try await eventually(details: "Keyboard focus: \(transition)",
                             observed: keyboardSnapshot + FocusTrail.report(for: self), condition,
                             file: file, line: line)
    }

}

/// Records each change in where keys go, and each key a test sends, so an expired focus
/// wait shows the order of events rather than only the final state.
@MainActor
final class FocusTrail {
    private static var trails: [ObjectIdentifier: FocusTrail] = [:]
    private var entries: [(ContinuousClock.Instant, String)] = []
    private var watcher: Task<Void, Never>?
    private let start = ContinuousClock.now

    /// Starts recording for `panel` until `stop`.
    static func record(_ panel: CitationWindow) -> FocusTrail {
        let trail = FocusTrail()
        trails[ObjectIdentifier(panel)] = trail
        trail.watcher = Task { @MainActor [weak panel, weak trail] in
            while !Task.isCancelled, let panel, let trail {
                trail.note(panel.keyboardState)
                try? await Task.sleep(for: .milliseconds(5))
            }
        }
        return trail
    }

    static func note(_ entry: String, for panel: CitationWindow) { trails[ObjectIdentifier(panel)]?.note(entry) }

    static func report(for panel: CitationWindow) -> String {
        guard let trail = trails[ObjectIdentifier(panel)] else { return "" }
        let lines = trail.entries.suffix(16).map { at, entry in
            "  +\((at - trail.start).components.seconds)s\((at - trail.start).components.attoseconds / 1_000_000_000_000_000)ms \(entry)"
        }
        return "\nFocus trail (oldest first):\n" + lines.joined(separator: "\n")
    }

    func stop(_ panel: CitationWindow) {
        watcher?.cancel()
        Self.trails[ObjectIdentifier(panel)] = nil
    }

    private func note(_ entry: String) {
        guard entries.last?.1 != entry else { return }
        entries.append((.now, entry))
        if entries.count > 64 { entries.removeFirst() }
    }
}

@MainActor
extension SceneDriver {
    func waitForDismissal(file: StaticString = #filePath, line: UInt = #line) async throws {
        let dismissal = try XCTUnwrap(dismissal, "Expected a picker dismissal.", file: file, line: line)
        var finished = false
        Task {
            await dismissal.value
            finished = true
        }
        try await eventually(details: "Picker dismissal did not finish.", { finished }, file: file, line: line)
    }
}

extension PreferenceValue {
    static func choice<Choice: RawRepresentable<String>>(_ choice: Choice) -> Self { .string(choice.rawValue) }
}

/// Sends one key press straight to a window, as AppKit delivers it.
@MainActor
func send(_ character: String, key: UInt16, flags: NSEvent.ModifierFlags = [], to window: NSWindow) throws {
    if let panel = window as? CitationWindow { FocusTrail.note("sent \(character.debugDescription)", for: panel) }
    window.sendEvent(try keyEvent(character, key: key, flags: flags, to: window))
}

@MainActor
func keyEvent(_ character: String, key: UInt16, flags: NSEvent.ModifierFlags, to window: NSWindow) throws -> NSEvent {
    try XCTUnwrap(NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags, timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, characters: character, charactersIgnoringModifiers: character,
        isARepeat: false, keyCode: key
    ))
}
