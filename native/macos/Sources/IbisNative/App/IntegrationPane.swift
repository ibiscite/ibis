import Combine
import Foundation

/// Settings and Welcome observe the same reply. Keep the setup turn off the
/// picker's connection because a system consent dialog can stay open.
@MainActor
final class IntegrationPane: ObservableObject {
    static let word = IntegrationPane(.wordStatus)
    static let obsidian = IntegrationPane(.obsidianStatus)
    static let libreOffice = IntegrationPane(.libreOfficeStatus)
    static let googleDocs = IntegrationPane(.googleDocsStatus)

    static func forApp(_ app: WritingApp) -> IntegrationPane {
        switch app {
        case .word: word
        case .obsidian: obsidian
        case .libreOffice: libreOffice
        case .googleDocs: googleDocs
        }
    }

    typealias Run = @MainActor (IntegrationAction, WordEffect?) async throws -> IntegrationResult
    private let read: IntegrationAction
    private var run: Run?
    @Published private(set) var result: IntegrationResult?
    @Published private(set) var busy = false
    @Published private(set) var progress: String?
    @Published private(set) var failure: String?

    init(_ read: IntegrationAction, run: Run? = nil) {
        self.read = read
        self.run = run
    }

    static func start(engine: EngineClient, binary: URL) {
        word.run = { try await WordPane.shared.perform($0, before: $1, engine: engine) }
        for pane in [obsidian, libreOffice, googleDocs] {
            pane.run = { action, _ in
                let result = try await engine.requestSystemIntegration(IntegrationRequest(
                    action: action, language: PickerWords.language, placementBlocked: nil, serverReady: nil))
                if result.docsServer == true { GoogleDocs.start(binary: binary) }
                return result
            }
        }
    }

    func refresh() { ask(read) }

    func ask(_ action: IntegrationAction, before: WordEffect? = nil, progress: String? = nil) {
        guard let run, !busy else { return }
        busy = true
        self.progress = progress
        failure = nil
        Task {
            defer { busy = false; self.progress = nil }
            do {
                result = try await run(action, before)
            } catch {
                failure = pickerError(error)
            }
        }
    }

    func showForReview(_ result: IntegrationResult) {
        run = nil
        self.result = result
    }
}
