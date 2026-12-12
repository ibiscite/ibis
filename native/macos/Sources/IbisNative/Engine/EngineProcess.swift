import Darwin
import Foundation

enum LinkError: LocalizedError, Equatable {
    case disconnected, invalidFrame, noEngine, changed

    var errorDescription: String? {
        let word: PickerWord = switch self {
        case .disconnected: .disconnected
        case .invalidFrame: .invalidFrame
        case .noEngine: .noEngine
        case .changed: .changed
        }
        return PickerWords.text(word)
    }
}

/// One ordered stream of engine turns. Its owner drops it on any malformed
/// or incomplete reply.
protocol EngineLink: AnyObject {
    func send(_ body: Data) throws
    func receive() throws -> Data
    var peerIsOpen: Bool { get }
}

/// The engine's Content-Length frames, bounded, over a descriptor to read and
/// one to write.
final class Frames {
    private static let separator = Data("\r\n\r\n".utf8)
    private static let header = "Content-Length: "
    private let input: Int32
    private let output: Int32
    private var buffer = Data()
    /// How long one read waits, in milliseconds; `nil` waits without limit.
    var readLimit: Int32?

    init(input: Int32, output: Int32) {
        self.input = input
        self.output = output
    }

    func send(_ body: Data) throws {
        guard (1...1024 * 1024).contains(body.count) else { throw LinkError.invalidFrame }
        var frame = Data("\(Self.header)\(body.count)\r\n\r\n".utf8)
        frame.append(body)
        try frame.withUnsafeBytes { bytes in
            guard let base = bytes.baseAddress else { throw LinkError.invalidFrame }
            var sent = 0
            while sent < bytes.count {
                let count = Darwin.write(output, base.advanced(by: sent), bytes.count - sent)
                if count < 0, errno == EINTR { continue }
                guard count > 0 else { throw LinkError.disconnected }
                sent += count
            }
        }
    }

    func receive() throws -> Data {
        func readMore() throws {
            if let readLimit {
                var event = pollfd(fd: input, events: Int16(POLLIN), revents: 0)
                var ready: Int32
                repeat { ready = poll(&event, 1, readLimit) } while ready < 0 && errno == EINTR
                guard ready > 0 else { throw LinkError.disconnected }
            }
            var chunk = [UInt8](repeating: 0, count: 8192)
            let capacity = chunk.count
            var count: Int
            repeat { count = Darwin.read(input, &chunk, capacity) } while count < 0 && errno == EINTR
            guard count > 0 else { throw LinkError.disconnected }
            buffer.append(contentsOf: chunk.prefix(count))
        }

        while buffer.range(of: Self.separator) == nil {
            guard buffer.count < 8192 else { throw LinkError.invalidFrame }
            try readMore()
        }
        guard let separator = buffer.range(of: Self.separator),
              separator.upperBound - buffer.startIndex <= 8192,
              let line = String(data: buffer[..<separator.lowerBound], encoding: .ascii),
              line.hasPrefix(Self.header),
              let length = Int(line.dropFirst(Self.header.count)),
              (1...16 * 1024 * 1024).contains(length) else {
            throw LinkError.invalidFrame
        }
        buffer.removeSubrange(..<separator.upperBound)
        while buffer.count < length { try readMore() }
        let body = Data(buffer.prefix(length))
        buffer.removeFirst(length)
        return body
    }
}

/// A single reader separates unsolicited changes from ordered replies.
/// Idle time has no deadline. Only a caller expecting a reply starts a timer.
private final class EngineInbox: @unchecked Sendable {
    private struct Header: Decodable {
        let id: UInt64?
    }

    private let lock = NSCondition()
    private var replies: [Data] = []
    private var failure: Error?

    func read(_ frames: Frames, changed: @Sendable (Result<Data, Error>) -> Void) {
        let decoder = JSONDecoder()
        do {
            while true {
                let data = try frames.receive()
                let header = try decoder.decode(Header.self, from: data)
                if header.id == nil {
                    changed(.success(data))
                    continue
                }
                lock.lock()
                guard replies.count < 2 else {
                    lock.unlock()
                    throw LinkError.invalidFrame
                }
                replies.append(data)
                lock.signal()
                lock.unlock()
            }
        } catch {
            lock.lock()
            failure = error
            lock.broadcast()
            lock.unlock()
            changed(.failure(error))
        }
    }

    func receive() throws -> Data {
        let deadline = Date().addingTimeInterval(30)
        lock.lock()
        defer { lock.unlock() }
        while replies.isEmpty {
            if let failure { throw failure }
            guard lock.wait(until: deadline) else { throw LinkError.disconnected }
        }
        return replies.removeFirst()
    }
}

/// The bundled `ibis` on the app's standard streams, the same way in as on
/// Windows and Linux: `__picker_daemon` or `__library_daemon` relays to the warm
/// engine, holds the delivery fence and, when no engine of this build can be
/// used, serves the app from an engine of its own.
final class EngineProcess: EngineLink {
    private let process: Process
    private let toEngine: FileHandle
    private let frames: Frames

    private let inbox = EngineInbox()

    init(binary: URL, configuration: URL?, arguments: [String],
         changed: @escaping @Sendable (Result<Data, Error>) -> Void = { _ in }) throws {
        let input = Pipe()
        let output = Pipe()
        let process = Process()
        process.executableURL = binary
        process.arguments = arguments
        process.standardInput = input
        process.standardOutput = output
        process.standardError = FileHandle.nullDevice
        if let configuration {
            var environment = ProcessInfo.processInfo.environment
            environment["IBIS_CONFIG_DIR"] = configuration.path
            process.environment = environment
        }
        let toEngine = input.fileHandleForWriting
        let fromEngine = output.fileHandleForReading
        for fd in [toEngine.fileDescriptor, fromEngine.fileDescriptor] {
            guard fcntl(fd, F_SETFD, FD_CLOEXEC) == 0 else { throw LinkError.noEngine }
        }
        // A write after the engine exits fails instead of signalling the app.
        guard fcntl(toEngine.fileDescriptor, F_SETNOSIGPIPE, 1) == 0 else { throw LinkError.noEngine }
        do {
            try process.run()
        } catch {
            throw LinkError.noEngine
        }
        let frames = Frames(input: fromEngine.fileDescriptor, output: toEngine.fileDescriptor)
        self.process = process
        self.toEngine = toEngine
        self.frames = frames
        DispatchQueue.global(qos: .userInitiated).async { [inbox] in
            defer { try? fromEngine.close() }
            inbox.read(frames, changed: changed)
        }
    }

    /// Closing its input ends the engine; one still running a moment later is stopped.
    deinit {
        try? toEngine.close()
        for _ in 0..<20 where process.isRunning { usleep(10_000) }
        if process.isRunning { process.terminate() }
    }

    func send(_ body: Data) throws { try frames.send(body) }

    func receive() throws -> Data { try inbox.receive() }

    var peerIsOpen: Bool { process.isRunning }
}
