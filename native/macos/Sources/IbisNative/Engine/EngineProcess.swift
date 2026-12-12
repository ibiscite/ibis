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
    var deadline = ContinuousClock.now + .milliseconds(PickerHelloMethod.deadlineMs)

    private func wait(_ fd: Int32, _ events: Int16) throws {
        while true {
            let left = ContinuousClock.now.duration(to: deadline)
            guard left > .zero else { throw LinkError.timedOut }
            let parts = left.components
            let ms = parts.seconds * 1000 + parts.attoseconds / 1_000_000_000_000_000
            var event = pollfd(fd: fd, events: events, revents: 0)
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

    func send(_ body: Data) throws {
        guard (1...1024 * 1024).contains(body.count) else { throw LinkError.invalidFrame }
        var frame = Data("\(Self.header)\(body.count)\r\n\r\n".utf8)
        frame.append(body)
        try frame.withUnsafeBytes { bytes in
            guard let base = bytes.baseAddress else { throw LinkError.invalidFrame }
            var sent = 0
            while sent < bytes.count {
                try wait(output, Int16(POLLOUT))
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
            repeat {
                try wait(input, Int16(POLLIN))
                count = Darwin.read(input, &chunk, capacity)
            } while count < 0 && (errno == EINTR || errno == EAGAIN)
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
        guard ContinuousClock.now < deadline else { throw LinkError.timedOut }
        return body
    }
}

/// The bundled `ibis` on the app's standard streams, the same way in as on
/// Windows and Linux: `__picker_daemon` or `__library_daemon` relays to the warm
/// engine, holds the delivery fence and, when no engine of this build can be
/// used, serves the app from an engine of its own.
final class EngineProcess: EngineLink {
    private let process: Process
    private let toEngine: FileHandle
    private let fromEngine: FileHandle
    private let frames: Frames
    var deadline: ContinuousClock.Instant {
        get { frames.deadline }
        set { frames.deadline = newValue }
    }

    init(binary: URL, configuration: URL?, arguments: [String]) throws {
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
            let flags = fcntl(fd, F_GETFL)
            guard flags >= 0, fcntl(fd, F_SETFL, flags | O_NONBLOCK) == 0,
                  fcntl(fd, F_SETFD, FD_CLOEXEC) == 0 else { throw LinkError.noEngine }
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
        self.fromEngine = fromEngine
        self.frames = frames
    }

    /// Closing its input ends the engine; one still running a moment later is stopped.
    deinit {
        try? toEngine.close()
        for _ in 0..<20 where process.isRunning { usleep(10_000) }
        if process.isRunning { process.terminate() }
        try? fromEngine.close()
    }

    func send(_ body: Data) throws { try frames.send(body) }

    func receive() throws -> Data { try frames.receive() }

    var peerIsOpen: Bool { process.isRunning }
}
