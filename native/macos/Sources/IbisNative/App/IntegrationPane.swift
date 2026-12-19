import Combine
import Foundation

/// Settings and Welcome observe the same reply. Keep the setup turn off the
/// picker's connection because a system consent dialog can stay open.
@MainActor
final class IntegrationPane: ObservableObject {
    static let word = IntegrationPane(.wordStatus)
    static let obsidian = IntegrationPane(.obsidianStatus)
    static let libreOffice = IntegrationPane(.libreOfficeStatus)

    static func forApp(_ app: WritingApp) -> IntegrationPane {
        switch app {
        case .word: word
        case .obsidian: obsidian
        case .libreOffice: libreOffice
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

    static func start(binary: URL) {
        let engine = EngineClient(binary: binary)
        word.run = { try await WordPane.shared.perform($0, before: $1, engine: engine) }
        for pane in [obsidian, libreOffice] {
            pane.run = { action, _ in
                try await engine.integration(IntegrationRequest(
                    action: action, language: PickerWords.language, placementBlocked: nil, serverReady: nil))
            }
        }
        // Only vaults previously chosen in Ibis may be updated on launch.
        if UserDefaults.standard.bool(forKey: vaultsKey) { obsidian.ask(.updateVaults) }
    }

    private static let vaultsKey = "obsidianPluginSetUp"

    func refresh() { ask(read) }

    func ask(_ action: IntegrationAction, before: WordEffect? = nil, progress: String? = nil) {
        guard let run, !busy else { return }
        busy = true
        self.progress = progress
        failure = nil
        Task {
            defer { busy = false; self.progress = nil }
            do {
                let reply = try await run(action, before)
                result = reply
                if self === Self.obsidian, reply.problem == nil {
                    UserDefaults.standard.set(reply.vaults.contains(where: \.installed), forKey: Self.vaultsKey)
                }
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
