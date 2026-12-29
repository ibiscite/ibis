import AppKit
import CIbisNative
import Foundation
import Synchronization

protocol EngineSession: EngineLink {
    func request(_ body: Data) throws -> Data
}

/// The Rust reader borrows this object until close joins it. It never waits
/// for the client queue, which can itself be waiting for the reply.
private final class Receiver: Sendable {
    let reply = Mutex<Data?>(nil)
    let changed: @Sendable (Result<Data, Error>) -> Void

    init(_ changed: @escaping @Sendable (Result<Data, Error>) -> Void) {
        self.changed = changed
    }

    func receive(_ event: UInt8, _ bytes: UnsafePointer<UInt8>?, _ length: Int) {
        guard event != 0, let bytes else {
            changed(.failure(LinkError.disconnected))
            return
        }
        let frame = Data(bytes: bytes, count: length)
        if event == 1 { reply.withLock { $0 = frame } }
        else { changed(.success(frame)) }
    }
}

final class NativeLink: EngineSession {
    private let handle: OpaquePointer
    private let receiver: Receiver
    @MainActor private static var announced = false

    init(binary: URL, configuration: URL?, changed: @escaping @Sendable (Result<Data, Error>) -> Void) throws {
        let opened = withUtf8(binary.path) { program in
            withUtf8(configuration?.path) { ibis_link_open(program, $0) }
        }
        guard let opened else { throw LinkError.noEngine }
        let receiver = Receiver(changed)
        guard ibis_link_on_frame(opened, { context, event, bytes, length in
            guard let context else { return }
            Unmanaged<Receiver>.fromOpaque(context).takeUnretainedValue().receive(event, bytes, length)
        }, Unmanaged.passUnretained(receiver).toOpaque()) else {
            ibis_link_close(opened)
            throw LinkError.disconnected
        }
        self.receiver = receiver
        handle = opened
        if ibis_link_private(opened) {
            DispatchQueue.main.async {
                guard !Self.announced else { return }
                Self.announced = true
                let alert = NSAlert()
                alert.alertStyle = .informational
                alert.messageText = "Ibis is using a private engine."
                alert.informativeText = "The background engine couldn’t start. You can keep working in this window."
                alert.runModal()
            }
        }
    }

    deinit {
        withExtendedLifetime(receiver) { ibis_link_close(handle) }
    }

    var peerIsOpen: Bool { ibis_link_alive(handle) }

    func request(_ body: Data) throws -> Data {
        let status = body.withUnsafeBytes { ibis_link_send(handle, $0.bindMemory(to: UInt8.self).baseAddress, $0.count) }
        switch status {
        case 0:
            guard let frame = receiver.reply.withLock({ value in
                defer { value = nil }
                return value
            }) else { throw LinkError.invalidFrame }
            return frame
        case 2: throw LinkError.timedOut
        case 3: throw LinkError.invalidFrame
        default: throw LinkError.disconnected
        }
    }
}
