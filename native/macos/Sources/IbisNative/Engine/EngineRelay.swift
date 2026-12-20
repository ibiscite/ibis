import Foundation

/// Each logical channel has one ordered caller. A delivery can answer the
/// same ID twice, with a native acknowledgement between its replies.
final class EngineChannelInbox: @unchecked Sendable {
    private struct Header: Decodable {
        let jsonrpc: String
        let id: UInt64?
        let method: String?
    }

    private let lock = NSCondition()
    private let queue: DispatchQueue
    private let changed: @Sendable (Result<Data, Error>) -> Void
    private var id: UInt64?
    private var replies: [Data] = []
    private var changes: [Result<Data, Error>] = []
    private var changeBytes = 0
    private var drainingChanges = false
    private var failure: Error?

    init(queue: DispatchQueue, changed: @escaping @Sendable (Result<Data, Error>) -> Void) {
        self.queue = queue
        self.changed = changed
    }

    func expect(id: UInt64) throws {
        try lock.withLock {
            if let failure { throw failure }
            guard replies.isEmpty else { throw LinkError.invalidFrame }
            self.id = id
        }
    }

    func route(_ frame: Data) throws {
        let header = try JSONDecoder().decode(Header.self, from: frame)
        try lock.withLock {
            guard failure == nil else { return }
            guard header.jsonrpc == "2.0" else { throw LinkError.invalidFrame }
            if let id = header.id {
                guard header.method == nil, id == self.id, replies.count < 2 else { throw LinkError.invalidFrame }
                replies.append(frame)
                lock.signal()
            } else {
                guard header.method != nil, changes.count < 32, changeBytes + frame.count <= 32 * 1024 * 1024 else {
                    throw LinkError.invalidFrame
                }
                changes.append(.success(frame))
                changeBytes += frame.count
                scheduleChanges()
            }
        }
    }

    func finish(_ error: Error) {
        lock.withLock {
            guard failure == nil else { return }
            failure = error
            if error is CancellationError { replies.removeAll() }
            changes = [.failure(error)]
            changeBytes = 0
            scheduleChanges()
            lock.broadcast()
        }
    }

    private func scheduleChanges() {
        guard !drainingChanges else { return }
        drainingChanges = true
        queue.async {
            let batch = self.lock.withLock {
                let batch = self.changes
                self.changes.removeAll(keepingCapacity: true)
                self.changeBytes = 0
                self.drainingChanges = false
                return batch
            }
            batch.forEach(self.changed)
        }
    }

    func receive(id: UInt64, until deadline: ContinuousClock.Instant) throws -> Data {
        try lock.withLock {
            guard self.id == id else { throw LinkError.invalidFrame }
            while true {
                let left = ContinuousClock.now.duration(to: deadline)
                guard left > .zero else { throw LinkError.timedOut }
                if !replies.isEmpty { return replies.removeFirst() }
                if let failure { throw failure }
                let parts = left.components
                _ = lock.wait(until: Date().addingTimeInterval(Double(parts.seconds) + Double(parts.attoseconds) / 1e18))
            }
        }
    }
}

/// One process and one ordered writer for the app's picker, Home, Settings,
/// and other isolated engine sessions. A retired channel number is never reused.
final class EngineRelay: @unchecked Sendable {
    private struct Channel {
        let inbox: EngineChannelInbox
        var opened = false
    }

    private let binary: URL
    private let configuration: URL?
    private let lock = NSLock()
    private let writer = DispatchQueue(label: "org.ibiscite.Ibis.relay.writer", qos: .userInitiated)
    private var process: EngineProcess?
    private var generation: UInt64 = 0
    private var nextChannel: UInt64 = 0
    private var channels: [UInt64: Channel] = [:]

    init(binary: URL, configuration: URL?) {
        self.binary = binary
        self.configuration = configuration
    }

    func channel(queue: DispatchQueue, changed: @escaping @Sendable (Result<Data, Error>) -> Void) throws -> EngineChannel {
        try lock.withLock {
            if process == nil {
                generation += 1
                let generation = self.generation
                process = try EngineProcess(binary: binary, configuration: configuration,
                                            arguments: ["__picker_daemon", "--app"], multiplexed: true) { [weak self] frame in
                    self?.receive(frame, generation: generation)
                }
            }
            guard channels.count < 32 else { throw LinkError.changed }
            nextChannel += 1
            let inbox = EngineChannelInbox(queue: queue, changed: changed)
            channels[nextChannel] = Channel(inbox: inbox)
            return EngineChannel(id: nextChannel, relay: self, inbox: inbox)
        }
    }

    private func receive(_ frame: Result<Data, Error>, generation: UInt64) {
        do {
            guard let envelope = try JSONSerialization.jsonObject(with: frame.get()) as? [String: Any],
                  let id = envelope["channel"] as? UInt64, id > 0 else { throw LinkError.invalidFrame }
            guard let inbox = lock.withLock({ self.generation == generation ? channels[id]?.inbox : nil }) else { return }
            if let message = envelope["frame"] {
                do {
                    try inbox.route(JSONSerialization.data(withJSONObject: message, options: .fragmentsAllowed))
                } catch {
                    retire(id, error: error)
                }
            } else {
                retire(id, error: LinkError.disconnected)
            }
        } catch {
            fail(generation: generation, error: error)
        }
    }

    private func fail(generation: UInt64, error: Error) {
        let retired = lock.withLock { () -> [UInt64: Channel] in
            guard self.generation == generation else { return [:] }
            let retired = channels
            channels.removeAll()
            process = nil
            return retired
        }
        retired.values.forEach { $0.inbox.finish(error) }
    }

    fileprivate func send(_ body: Data, on id: UInt64, until deadline: ContinuousClock.Instant) throws {
        var envelope = Data("{\"channel\":\(id),\"frame\":".utf8)
        envelope.append(body)
        envelope.append(0x7d)
        guard envelope.count <= 1024 * 1024 else { throw LinkError.invalidFrame }
        try writer.sync {
            let (process, generation) = try lock.withLock {
                guard let process = self.process, channels[id] != nil else { throw LinkError.disconnected }
                channels[id]?.opened = true
                return (process, self.generation)
            }
            do {
                try process.send(envelope, until: deadline)
            } catch {
                // A failed write may have left part of an outer frame on the pipe.
                fail(generation: generation, error: error)
                throw error
            }
        }
    }

    fileprivate func peerIsOpen(_ id: UInt64) -> Bool {
        lock.withLock { channels[id] != nil && process?.peerIsOpen == true }
    }

    fileprivate func retire(_ id: UInt64, error: Error) {
        let (channel, generation) = lock.withLock { (channels.removeValue(forKey: id), self.generation) }
        channel?.inbox.finish(error)
        guard channel?.opened == true else { return }
        writer.async {
            guard let process = self.lock.withLock({ self.generation == generation ? self.process : nil }) else { return }
            do {
                try process.send(Data("{\"channel\":\(id)}".utf8), until: .now + .seconds(1))
            } catch {
                self.fail(generation: generation, error: error)
            }
        }
    }
}

final class EngineChannel: EngineLink, @unchecked Sendable {
    private let id: UInt64
    private let relay: EngineRelay
    private let inbox: EngineChannelInbox
    var deadline = ContinuousClock.now + .milliseconds(PickerHelloMethod.deadlineMs)
    private var requestID: UInt64?

    fileprivate init(id: UInt64, relay: EngineRelay, inbox: EngineChannelInbox) {
        self.id = id
        self.relay = relay
        self.inbox = inbox
    }

    deinit { relay.retire(id, error: LinkError.disconnected) }

    func expect(id: UInt64) throws {
        try inbox.expect(id: id)
        requestID = id
    }

    func send(_ body: Data) throws { try relay.send(body, on: id, until: deadline) }

    func receive() throws -> Data {
        guard let requestID else { throw LinkError.invalidFrame }
        return try inbox.receive(id: requestID, until: deadline)
    }

    func cancel() { relay.retire(id, error: CancellationError()) }

    var peerIsOpen: Bool { relay.peerIsOpen(id) }
}

/// Cancellation of an isolated long wait releases its channel even while its
/// caller's ordered queue is blocked on the reply.
final class EngineWait: @unchecked Sendable {
    private let lock = NSLock()
    private var cancelled = false
    private weak var link: EngineChannel?

    func attach(_ link: EngineChannel) throws {
        try lock.withLock {
            guard !cancelled else { throw CancellationError() }
            self.link = link
        }
    }

    func detach() { lock.withLock { link = nil } }

    func cancel() {
        let link = lock.withLock {
            cancelled = true
            return self.link
        }
        link?.cancel()
    }
}

struct EngineChangeCursor {
    let epoch: UInt64
    let session: String?
    private var sequence: UInt64

    init(_ snapshot: ChangeSnapshot) {
        epoch = snapshot.epoch
        session = snapshot.session
        sequence = snapshot.sequence
    }

    private func matches(_ change: Change) -> Bool {
        guard change.epoch == epoch else { return false }
        switch change.event {
        case .opened, .delivery, .job:
            return session != nil && change.session == session
        case .settings, .library:
            return change.session == nil
        case .resync:
            // The server can replace a pending private or public change with resync.
            return change.session == nil || change.session == session
        }
    }

    func contains(_ change: Change) -> Bool { matches(change) && change.sequence <= sequence }

    mutating func accept(_ change: Change) -> Bool {
        guard matches(change), change.sequence > sequence else { return false }
        sequence = change.sequence
        return true
    }
}
