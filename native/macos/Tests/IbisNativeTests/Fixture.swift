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
    private var daemon: DaemonSocket?

    init() throws {
        let package = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
            .deletingLastPathComponent().deletingLastPathComponent()
        let repo = package.deletingLastPathComponent().deletingLastPathComponent()
        let target = ProcessInfo.processInfo.environment["CARGO_TARGET_DIR"].map(URL.init(fileURLWithPath:))
            ?? repo.appendingPathComponent("target")
        binary = target.appendingPathComponent("debug/ibis")
        guard FileManager.default.isExecutableFile(atPath: binary.path) else {
            throw XCTSkip("Build the bundled engine with scripts/native-macos.sh build first.")
        }
        root = package.appendingPathComponent(".build/Fixtures/\(UUID().uuidString)")
        library = root.appendingPathComponent("Invented.csljson")
        configuration = root.appendingPathComponent("Config")
        try FileManager.default.createDirectory(at: configuration, withIntermediateDirectories: true)
        try Data(Self.records.utf8).write(to: library)
    }

    deinit {
        stop()
        try? FileManager.default.removeItem(at: root)
    }

    func client(binary: URL? = nil) -> EngineClient {
        EngineClient(binary: binary ?? self.binary, configuration: configuration)
    }

    var opening: PickerOpenRequest {
        PickerOpenRequest(app: "com.apple.TextEdit", file: library.path, identity: nil, language: .enUS, reload: nil, resume: nil, site: nil)
    }

    var settings: URL {
        configuration.appendingPathComponent("com.ibiscite.ibis.native/settings.json")
    }

    @discardableResult
    func identifyDaemon(binary: URL? = nil) throws -> Int32 {
        let connection = try DaemonSocket(DaemonEndpoint(binary: binary ?? self.binary, configuration: configuration))
        daemon = connection
        return connection.pid
    }

    func stop(signal: Int32 = SIGTERM) {
        guard let daemon else { return }
        if daemon.peerIsOpen { _ = kill(daemon.pid, signal) }
        self.daemon = nil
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
    /// The session's state after typing `query`, with the preview of what Return would deliver.
    func typed(_ query: String) async throws -> PickerState { try await act(.type(query: query)) }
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
extension PickerPanel {
    /// Everything that decides where the next key goes.
    var keyboardSnapshot: String {
        focusSnapshot + ", keyboardFocus=\(keyboardFocus.map { String(describing: $0.wrappedValue) } ?? "unbound"), "
            + "searchFocus=\(searchField?.hasFocus == true), pickerOpen=\(pickerIsOpen), settled=\(store.settled), "
            + "opening=\(store.isOpening), editing=\(store.editing != nil)"
    }

    /// Waits for one named focus transition. An expired wait reports the window, responder and picker state.
    func waitForFocus(_ transition: String, file: StaticString = #filePath, line: UInt = #line,
                      _ condition: () -> Bool) async throws {
        try await eventually(details: "Keyboard focus: \(transition)", observed: keyboardSnapshot, condition,
                             file: file, line: line)
    }

    /// Moves SwiftUI focus to a footer or notice control and waits until it holds it.
    func focus(_ control: PickerControl, file: StaticString = #filePath, line: UInt = #line) async throws {
        keyboardFocus?.wrappedValue = control
        try await waitForFocus("\(control) takes focus from search", file: file, line: line) {
            keyboardFocus?.wrappedValue == control && searchField?.hasFocus == false
        }
    }
}

@MainActor
extension PickerStore {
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
