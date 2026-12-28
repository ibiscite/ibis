import Darwin
import Foundation
import XCTest
@testable import IbisNative

final class EditorRequestsTests: XCTestCase {
    @MainActor
    func testEditorSubscriptionAndDeliveryUseTheRequestedFormat() async throws {
        let fixture = try Fixture()
        let (body, response) = try await withEditorRequest(fixture, query: "format=biblatex&command=textcite") { engine, id, _ in
            let token = UUID().uuidString.replacingOccurrences(of: "-", with: "").lowercased()
            let picker = try await engine.openWhenRead(PickerOpenRequest(app: nil, appRun: nil, editor: id, file: nil,
                                                               historyDocument: nil, identity: nil, language: .enUS, presentation: nil, reload: nil,
                                                               resume: false, rowsFirst: nil, site: nil, summoned: true, writerToken: nil))
            XCTAssertEqual(picker.state.screen.deliveryPlan.action, .sendToEditor)
            XCTAssertEqual(picker.state.screen.deliveryPlan.title, "Send to Editor")
            let state = try await engine.act(.type(query: "lanterns"))
            let preview = try XCTUnwrap(state.screen.preview)
            let delivery = PickerDeliverRequest(contentHash: preview.contentHash, delivery: token,
                                                intent: .return(shown: .sendToEditor, shownReason: nil),
                                                refusal: nil, ticket: preview.ticket)
            let receipt = try await engine.deliver(delivery) { grant in
                XCTAssertEqual(grant.editor?.copy, false)
                XCTAssertEqual(grant.plan.action, .sendToEditor)
                return 1
            }
            XCTAssertNil(receipt)
        }
        XCTAssertEqual((response as? HTTPURLResponse)?.statusCode, 200)
        XCTAssertEqual(String(decoding: body, as: UTF8.self), #"\textcite{vale2024lanterns}"#)
    }
}

extension XCTestCase {
    @MainActor
    func withEditorRequest(_ fixture: Fixture, query: String,
                           beforeGrant: @escaping @Sendable () -> Void = {},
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
        let engine = EngineClient(binary: fixture.binary, configuration: fixture.configuration, beforeGrant: beforeGrant)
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
