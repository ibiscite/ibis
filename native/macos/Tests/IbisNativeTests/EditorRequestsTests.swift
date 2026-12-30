import Darwin
import Foundation
import XCTest
@testable import IbisNative

final class EditorRequestsTests: XCTestCase {
    @MainActor
    func testEditorGetsOneAnswerEvenWhenItsOptionalCopyFails() async throws {
        let fixture = try Fixture()
        let (body, response) = try await withEditorRequest(fixture, query: "format=biblatex&command=textcite&clipboard=1") { engine, id, _ in
            let opened = try await engine.openWhenRead(PickerOpenRequest(app: nil, appRun: nil, choose: nil, editor: id, file: nil,
                historyDocument: nil, identity: nil, language: .enUS, practice: nil, presentation: nil, reload: nil,
                resume: false, site: nil, summoned: true, vault: nil, writerToken: nil))
            let scene = try await engine.find("lanterns", in: opened.revision)
            try await engine.press(try XCTUnwrap(scene.main), in: scene)
            let task = try await engine.nextTask(in: opened.revision)
            guard case let .copy(_, _, text) = task.task else { return XCTFail("Expected only the extra copy") }
            XCTAssertEqual(text, scene.citation?.text)
            XCTAssertEqual(task.clipboardGuard, 7)
            try await engine.pickerInput(PickerDoneMethod.self, .init(id: task.id, outcome: .failed))
            // The editor's format reminder is already on screen before the copy fails.
            let failed = try await engine.draw(in: opened.revision, after: scene.number) {
                $0.says.contains { $0.outside != nil }
            }
            XCTAssertNil(failed.citation)
            XCTAssertTrue(failed.says.contains { $0.outside == $0.text })
        }
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
        XCTAssertEqual(String(decoding: body, as: UTF8.self), #"\textcite{vale2024lanterns}"#)
    }

    @MainActor
    func testEditorSubscriptionAndDeliveryUseTheRequestedFormat() async throws {
        let fixture = try Fixture()
        let (body, response) = try await withEditorRequest(fixture, query: "format=biblatex&command=textcite") { engine, id, _ in
            let opened = try await engine.openWhenRead(PickerOpenRequest(app: nil, appRun: nil, choose: nil, editor: id, file: nil,
                historyDocument: nil, identity: nil, language: .enUS, practice: nil, presentation: nil, reload: nil,
                resume: false, site: nil, summoned: true, vault: nil, writerToken: nil))
            let scene = try await engine.find("lanterns", in: opened.revision)
            let main = try XCTUnwrap(scene.main)
            XCTAssertEqual(scene.buttons.first { $0.id == main }?.label, "Send to Editor")
            try await engine.press(main, in: scene)
        }
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
        XCTAssertEqual(String(decoding: body, as: UTF8.self), #"\textcite{vale2024lanterns}"#)
    }
}

extension XCTestCase {
    @MainActor
    func withEditorRequest(_ fixture: Fixture, query: String,
                           onEnd: @escaping (String) -> Void = { _ in },
                           perform: (EngineClient, String, () -> Void) async throws -> Void) async throws -> (Data, URLResponse) {
        let port = try localPort()
        try FileManager.default.createDirectory(at: fixture.settings.deletingLastPathComponent(),
                                                 withIntermediateDirectories: true)
        let token = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
        let settings: [String: Any] = [
            "schema_version": 2,
            "library": ["bibtex": fixture.library.path],
            "editor_endpoint": ["port": port, "token": token]
        ]
        try JSONSerialization.data(withJSONObject: settings).write(to: fixture.settings)
        try fixture.identifyDaemon()
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration)
        let waiting = engine.separateConnection()
        _ = try await waiting.desktopChanges()
        let status = try await engine.readSettings()
        let address = try XCTUnwrap(status.editorEndpoint.address)
        var url = try XCTUnwrap(URLComponents(string: address))
        url.query = query

        let opened = expectation(description: "the editor's request reaches the Mac client")
        let ended = expectation(description: "the Mac client learns the request ended")
        var request: String?
        let listener = EditorRequests(engine: waiting, open: { id in
            request = id
            opened.fulfill()
            return true
        }, ended: { id in
            XCTAssertEqual(id, request)
            onEnd(id)
            ended.fulfill()
        })
        listener.start()
        defer { listener.stop() }

        let config = URLSessionConfiguration.ephemeral
        config.connectionProxyDictionary = [:]
        config.timeoutIntervalForRequest = 8
        let session = URLSession(configuration: config)
        defer { session.invalidateAndCancel() }
        let endpoint = try XCTUnwrap(url.url)
        let editor = Task { try await session.data(from: endpoint) }
        await fulfillment(of: [opened], timeout: 6)

        let id = try XCTUnwrap(request)
        try await perform(engine, id) {
            editor.cancel()
            session.invalidateAndCancel()
        }
        await fulfillment(of: [ended], timeout: 6)
        return try await editor.value
    }

    private func localPort() throws -> UInt16 {
        let fd = socket(AF_INET, SOCK_STREAM, 0)
        guard fd >= 0 else { throw POSIXError(.EIO) }
        defer { close(fd) }
        var address = sockaddr_in()
        var size = socklen_t(MemoryLayout<sockaddr_in>.size)
        address.sin_len = UInt8(size)
        address.sin_family = sa_family_t(AF_INET)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        let named = withUnsafeMutablePointer(to: &address) { address in
            address.withMemoryRebound(to: sockaddr.self, capacity: 1) { raw in
                Darwin.bind(fd, raw, size) == 0 && Darwin.getsockname(fd, raw, &size) == 0
            }
        }
        guard named else { throw POSIXError(.EADDRNOTAVAIL) }
        return UInt16(bigEndian: address.sin_port)
    }
}
