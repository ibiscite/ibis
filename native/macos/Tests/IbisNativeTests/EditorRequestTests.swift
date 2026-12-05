import CIbisNative
import Darwin
import Foundation
import XCTest
@testable import IbisNative

/// An editor's Cite as You Write request through the real engine, the app's
/// own wait for it and the picker store, with invented data.
final class EditorRequestTests: XCTestCase {
    private let token = "0123456789abcdef0123456789abcdef"

    @MainActor
    func testAnEditorsRequestOpensThePickerAndGetsTheCitationChosenOrNothingOnEscape() async throws {
        let fixture = try Fixture()
        let port = try Self.freePort()
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                withIntermediateDirectories: true)
        try Data(#"{"schema_version":2,"editor_endpoint":{"port":\#(port),"token":"\#(token)"}}"#.utf8)
            .write(to: fixture.settings)
        try fixture.identifyDaemon()
        var writes = 0
        var delivered = 0
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { grant in
            XCTAssertEqual(grant.editor?.copy, false)
            writes += 1
            return 1
        }, nativePasteDecision: { _, _, _ in IbisCopied })
        store.didDeliver = { delivered += 1 }
        let requests = EditorRequests(engine: fixture.client(), open: { store.presentForEditor($0) },
                                      ended: { if store.editorRequest == $0 { store.dismiss() } })
        requests.start()
        defer {
            requests.stop()
            store.dismiss()
        }
        // The port opens once the app waits for editors.
        var probe = ""
        let deadline = ContinuousClock.now + .seconds(10)
        while probe != "ready", ContinuousClock.now < deadline {
            probe = (try? await cayw(port, "probe=true")) ?? ""
            if probe != "ready" { try await Task.sleep(for: .milliseconds(50)) }
        }
        XCTAssertEqual(probe, "ready")

        // A pick opens the picker for the editor; Return sends the citation there.
        let picked = Task { try await cayw(port, "format=pandoc") }
        try await eventually { store.editorRequest != nil && store.libraryReady && store.settled }
        XCTAssertEqual(store.deliveryTitle, "Send to Editor")
        store.type("lanterns")
        store.deliver()
        let citation = try await picked.value
        XCTAssertEqual(citation, "@vale2024lanterns")
        try await eventually { delivered == 1 && !store.isDelivering }
        XCTAssertEqual(writes, 1)

        // Escape as the picker opens is a no: the editor gets an empty answer.
        let declined = Task { try await cayw(port, "format=pandoc") }
        try await eventually { store.editorRequest != nil }
        store.dismiss()
        let nothing = try await declined.value
        XCTAssertEqual(nothing, "")
    }

    private func cayw(_ port: UInt16, _ query: String) async throws -> String {
        let session = URLSession(configuration: .ephemeral)
        defer { session.invalidateAndCancel() }
        let url = try XCTUnwrap(URL(string: "http://127.0.0.1:\(port)/\(token)/better-bibtex/cayw?\(query)"))
        let (data, _) = try await session.data(from: url)
        return String(decoding: data, as: UTF8.self)
    }

    /// A port no program holds now, so the test never meets Ibis's own.
    private static func freePort() throws -> UInt16 {
        let socket = Darwin.socket(AF_INET, SOCK_STREAM, 0)
        guard socket >= 0 else { throw POSIXError(.EBADF) }
        defer { close(socket) }
        var address = sockaddr_in()
        address.sin_family = sa_family_t(AF_INET)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        var length = socklen_t(MemoryLayout<sockaddr_in>.size)
        let bound = withUnsafeMutablePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { address in
                Darwin.bind(socket, address, length) == 0 && getsockname(socket, address, &length) == 0
            }
        }
        guard bound else { throw POSIXError(.EADDRINUSE) }
        return UInt16(bigEndian: address.sin_port)
    }
}
