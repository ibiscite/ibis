import Darwin
import Foundation

enum LinkError: LocalizedError, Equatable {
    case timedOut, disconnected, invalidFrame, noEngine, changed

    var errorDescription: String? {
        let word: PickerWord = switch self {
        case .timedOut: .timedOut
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
    var deadline: ContinuousClock.Instant { get set }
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
    private func waitForOutput(until deadline: ContinuousClock.Instant) throws {
        while true {
            let left = ContinuousClock.now.duration(to: deadline)
            guard left > .zero else { throw LinkError.timedOut }
            let parts = left.components
            let ms = parts.seconds * 1000 + parts.attoseconds / 1_000_000_000_000_000
            var event = pollfd(fd: output, events: Int16(POLLOUT), revents: 0)
            let ready = poll(&event, 1, Int32(clamping: max(1, ms)))
            if ready == 0 || (ready < 0 && errno == EINTR) { continue }
            guard ready > 0 else { throw LinkError.disconnected }
            return
        }
    }

    init(input: Int32, output: Int32) {
        self.input = input
        self.output = output
    }

    func send(_ body: Data, until deadline: ContinuousClock.Instant) throws {
        guard (1...1024 * 1024).contains(body.count) else { throw LinkError.invalidFrame }
        var frame = Data("\(Self.header)\(body.count)\r\n\r\n".utf8)
        frame.append(body)
        try frame.withUnsafeBytes { bytes in
            guard let base = bytes.baseAddress else { throw LinkError.invalidFrame }
            var sent = 0
            while sent < bytes.count {
                try waitForOutput(until: deadline)
                let count = Darwin.write(output, base.advanced(by: sent), bytes.count - sent)
                if count < 0, errno == EINTR || errno == EAGAIN { continue }
                guard count > 0 else { throw LinkError.disconnected }
                sent += count
            }
        }
        guard ContinuousClock.now < deadline else { throw LinkError.timedOut }
    }

    func receive() throws -> Data {
        func readMore() throws {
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

    func read(_ frames: Frames, changed: (@Sendable (Result<Data, Error>) -> Void)?) {
        let decoder = JSONDecoder()
        do {
            while true {
                let data = try frames.receive()
                // The Word server sends its startup status as a raw JSON frame.
                if let changed, try decoder.decode(Header.self, from: data).id == nil {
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
            changed?(.failure(error))
        }
    }

    func receive(until deadline: ContinuousClock.Instant) throws -> Data {
        lock.lock()
        defer { lock.unlock() }
        while true {
            let left = ContinuousClock.now.duration(to: deadline)
            guard left > .zero else { throw LinkError.timedOut }
            if !replies.isEmpty { return replies.removeFirst() }
            if let failure { throw failure }
            let parts = left.components
            let seconds = Double(parts.seconds) + Double(parts.attoseconds) / 1e18
            _ = lock.wait(until: Date().addingTimeInterval(seconds))
        }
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
    var deadline = ContinuousClock.now + .milliseconds(PickerHelloMethod.deadlineMs)

    private let inbox = EngineInbox()

    init(binary: URL, configuration: URL?, arguments: [String], multiplexed: Bool = false,
         changed: (@Sendable (Result<Data, Error>) -> Void)? = nil) throws {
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
        // A full pipe spends the write budget and a broken one cannot signal the app.
        let fd = toEngine.fileDescriptor
        let flags = fcntl(fd, F_GETFL)
        guard flags >= 0, fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0,
              fcntl(fd, F_SETNOSIGPIPE, 1) == 0 else { throw LinkError.noEngine }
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
            if multiplexed, let changed {
                do {
                    while true { changed(.success(try frames.receive())) }
                } catch {
                    changed(.failure(error))
                }
            } else {
                inbox.read(frames, changed: changed)
            }
        }
    }

    /// Closing input lets the relay release its channels. Foundation reaps its child.
    deinit {
        try? toEngine.close()
        DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + .milliseconds(200)) { [process] in
            if process.isRunning { process.terminate() }
        }
    }

    func send(_ body: Data) throws { try send(body, until: deadline) }

    func send(_ body: Data, until deadline: ContinuousClock.Instant) throws { try frames.send(body, until: deadline) }

    func receive() throws -> Data { try inbox.receive(until: deadline) }

    func receiveInBackground(until: ContinuousClock.Instant) async throws -> Data {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .utility).async { [inbox] in
                continuation.resume(with: Result { try inbox.receive(until: until) })
            }
        }
    }

    var peerIsOpen: Bool { process.isRunning }
}
