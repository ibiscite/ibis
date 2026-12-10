import Darwin
import Foundation
import XCTest
@testable import IbisNative

final class DaemonSocketTests: XCTestCase {
    private static let ready = #"{"ready":{"pid":123,"library_loads":0,"cli_connections":0,"mcp_sessions":0}}"#
    private static let differentBuild = #"{"different-build":{"protocol":2,"version":"0.1.0","modified_ns":12,"bytes":34}}"#
    private static let busy = #""busy""#
    private static let draining = #""draining""#

    func testWelcomeFrames() async throws {
        let peer = try HandshakePeer()
        let endpoint = try DaemonEndpoint(binary: peer.helper, configuration: nil)
        let refusals: [(String?, DaemonError)] = [
            (Self.busy, .atCapacity), (Self.draining, .draining), (Self.differentBuild, .differentBuild),
            (#"{"different-build":{}}"#, .invalidFrame), (#"{"ready":{"pid":123},"draining":null}"#, .invalidFrame),
            (#""unexpected""#, .invalidFrame), (nil, .disconnected),
        ]
        async let requests = peer.serve([Self.ready] + refusals.map(\.0))
        XCTAssertEqual(try DaemonSocket(endpoint).pid, 123)
        for (_, reason) in refusals {
            XCTAssertThrowsError(try DaemonSocket(endpoint)) { XCTAssertEqual($0 as? DaemonError, reason) }
        }
        let received = try await requests
        XCTAssertTrue(received.isEmpty)
    }

    func testMissingListenerAndWrongPeer() throws {
        let peer = try HandshakePeer()
        let endpoint = try DaemonEndpoint(binary: peer.helper, configuration: nil)
        try FileManager.default.removeItem(atPath: endpoint.socket)
        XCTAssertThrowsError(try DaemonSocket(endpoint)) { XCTAssertEqual($0 as? DaemonError, .disconnected) }
        try Data().write(to: URL(fileURLWithPath: endpoint.socket))
        XCTAssertThrowsError(try DaemonSocket(endpoint)) { XCTAssertEqual($0 as? DaemonError, .wrongPeer) }
    }

    func testStartupRecoversBeforeSendingSettingsChangeOnce() async throws {
        for reply in [Self.busy, Self.draining, Self.differentBuild, nil] {
            let peer = try HandshakePeer()
            async let requests = peer.serve([reply, Self.ready])
            do {
                _ = try await EngineClient(binary: peer.helper).resetSettings()
                XCTFail("The peer drops the settings reply.")
            } catch {
                XCTAssertEqual(error as? DaemonError, .disconnected)
            }
            let received = try await requests
            XCTAssertEqual(received, [SettingsChangeMethod.name])
            XCTAssertEqual(try peer.calls(), ["__picker_endpoint", "__picker_endpoint"])
        }
    }

    func testBusyReadStopsAfterOneRecoveryAttempt() async throws {
        let peer = try HandshakePeer()
        async let requests = peer.serve([Self.busy, Self.busy])
        do {
            _ = try await EngineClient(binary: peer.helper).readSettings()
            XCTFail("The peer stayed busy.")
        } catch {
            XCTAssertEqual(error as? DaemonError, .atCapacity)
        }
        let received = try await requests
        XCTAssertTrue(received.isEmpty)
        XCTAssertEqual(try peer.calls(), ["__picker_endpoint", "__picker_endpoint"])
    }

    func testDifferentBuildDefersToBundledDecisionWithoutFallback() async throws {
        let refusals: [(Int, DaemonError)] = [(6, .newerEngine), (7, .wrongPeer), (5, .differentBuild)]
        for (retryStatus, reason) in refusals {
            let peer = try HandshakePeer(retryStatus: retryStatus)
            async let requests = peer.serve([Self.differentBuild])
            do {
                _ = try await EngineClient(binary: peer.helper).readSettings()
                XCTFail("Discovery never verified a matching daemon.")
            } catch {
                XCTAssertEqual(error as? DaemonError, reason)
            }
            let received = try await requests
            XCTAssertTrue(received.isEmpty)
            XCTAssertEqual(try peer.calls(), ["__picker_endpoint", "__picker_endpoint"])
        }
    }
}

/// An isolated Unix listener and an invented endpoint descriptor.
private final class HandshakePeer: Sendable {
    private static let hello = #"{"build":{"protocol":1,"version":"0.1.0","modified_ns":12,"bytes":34},"mode":"picker"}"#
    private let root: URL
    private let listener: Int32
    let helper: URL

    init(retryStatus: Int = 0) throws {
        // Use a short path to fit in sockaddr_un.sun_path.
        root = URL(fileURLWithPath: "/tmp/ibis-hello-\(UUID())")
        helper = root.appendingPathComponent("endpoint")
        let socket = root.appendingPathComponent("peer").path
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: false,
                                                attributes: [.posixPermissions: 0o700])
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        do {
            guard fd >= 0 else { throw POSIXError(.EIO) }
            try """
            #!/bin/sh
            status=0
            if [ -e "$0.calls" ]; then status=\(retryStatus); fi
            printf '%s\\n' "$1" >> "$0.calls"
            [ "$1" = __picker_endpoint ] || exit 69
            [ "$status" = 0 ] || exit "$status"
            cat <<'JSON'
            {"socket":"\(socket)","delivery_lock":"\(root.path)/delivery","hello":\(Self.hello)}
            JSON
            """.write(to: helper, atomically: true, encoding: .utf8)
            try FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: helper.path)

            let path = socket.utf8CString
            var address = sockaddr_un()
            let length = UInt8(MemoryLayout<sockaddr_un>.offset(of: \.sun_path)! + path.count)
            address.sun_family = sa_family_t(AF_UNIX)
            address.sun_len = length
            withUnsafeMutableBytes(of: &address.sun_path) { $0.copyBytes(from: path.map { UInt8(bitPattern: $0) }) }
            let bound = withUnsafePointer(to: &address) {
                $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(fd, $0, socklen_t(length)) }
            }
            guard bound == 0, listen(fd, 4) == 0 else { throw POSIXError(.EIO) }
        } catch {
            if fd >= 0 { close(fd) }
            try? FileManager.default.removeItem(at: root)
            throw error
        }
        listener = fd
    }

    deinit {
        close(listener)
        try? FileManager.default.removeItem(at: root)
    }

    func calls() throws -> [String] {
        try String(contentsOf: helper.appendingPathExtension("calls"), encoding: .utf8)
            .split(separator: "\n").map(String.init)
    }

    /// Collect any RPC sent after each Hello, then close without answering it.
    func serve(_ replies: [String?]) async throws -> [String] {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global().async {
                continuation.resume(with: Result {
                    try replies.compactMap { reply in try self.accept(reply) }
                })
            }
        }
    }

    private func accept(_ reply: String?) throws -> String? {
        var event = pollfd(fd: listener, events: Int16(POLLIN), revents: 0)
        guard poll(&event, 1, 5_000) > 0 else { throw POSIXError(.ETIMEDOUT) }
        let fd = Darwin.accept(listener, nil, nil)
        guard fd >= 0 else { throw POSIXError(.EIO) }
        defer { close(fd) }
        guard fcntl(fd, F_SETNOSIGPIPE, 1) == 0 else { throw POSIXError(.EIO) }
        let frames = Frames(input: fd, output: fd)
        frames.readLimit = 5_000
        let hello = try JSONSerialization.jsonObject(with: frames.receive()) as? NSDictionary
        let expected = try JSONSerialization.jsonObject(with: Data(Self.hello.utf8)) as? NSDictionary
        XCTAssertEqual(hello, expected)
        guard let reply else { return nil }
        try frames.send(Data(reply.utf8))
        // Keep refusals live until the client closes, just like DifferentBuild.
        let request: Data
        do {
            request = try frames.receive()
        } catch DaemonError.disconnected {
            return nil
        }
        let rpc = try XCTUnwrap(JSONSerialization.jsonObject(with: request) as? [String: Any])
        return try XCTUnwrap(rpc["method"] as? String)
    }
}
