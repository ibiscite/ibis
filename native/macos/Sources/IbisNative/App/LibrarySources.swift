import Combine
import Foundation

/// The saved source, the picker's last engine observation and the shared chooser result.
@MainActor
final class LibrarySources: ObservableObject {
    enum Choice {
        case file(URL)
        case mine
        case zotero(restoreNightly: Bool)
    }

    @Published private(set) var saved: SettingsLibrary?
    @Published private(set) var sessionFile: URL?
    /// Ibis's own library has no saved source, so a missing one says something only once the settings are read.
    @Published private var isRead = false
    @Published private(set) var opened: PickerOpenResult?
    @Published private(set) var isReplacing = false
    @Published private(set) var replacementProblem: String?
    /// The inline engine refusal stays visible while another choice is checked.
    @Published private(set) var replacementMessage: String?
    private(set) var savedTray: TrayLibrary?

    init(sessionFile: URL? = nil) {
        self.sessionFile = sessionFile
    }

    func read(_ settings: SettingsResult) {
        let source = settings.libraries.first
        // A newer existence check can disprove the last opening's condition.
        // A present file still needs an opening to confirm that it can be read.
        if let source, let file = source.file, let library = opened?.libraries.first,
           library.isFile(at: URL(fileURLWithPath: file)), (library.condition == .missing) != source.missing {
            opened = nil
        }
        guard savedTray != settings.trayLibrary || saved != source else { return }
        // A source without a file is Zotero. Its status can change independently.
        if saved?.file != source?.file || (saved == nil) != (source == nil) {
            replacementMessage = nil
        }
        savedTray = settings.trayLibrary
        saved = source
        isRead = true
    }

    /// The file Ibis uses, or the name of a library without one. The first is the one it started with.
    var changes: some Publisher<Void, Never> {
        $sessionFile.combineLatest($saved, $isRead)
            .filter { $0 != nil || $2 }
            .map { session, saved, _ in [session?.path ?? saved?.file, session == nil ? saved?.name : nil] }
            .debounce(for: .zero, scheduler: RunLoop.main).removeDuplicates().dropFirst().map { _ in }
    }

    func confirmOpening(_ result: PickerOpenResult) { opened = result }

    /// Validate a choice and update the shared row only after the engine saves it.
    func replace(with choice: Choice, using engine: EngineClient) async throws -> SettingsResult {
        isReplacing = true
        replacementProblem = nil
        defer { isReplacing = false }
        do {
            let result: SettingsResult
            switch choice {
            case let .file(file): result = try await engine.chooseLibrary(file)
            case .mine: result = try await engine.changeSettings(.useMyLibrary)
            case let .zotero(restoreNightly): result = try await engine.chooseZotero(restoreNightly: restoreNightly)
            }
            sessionFile = nil
            opened = nil
            read(result)
            replacementMessage = nil
            return result
        } catch {
            replacementProblem = pickerError(error)
            // The engine's own words; a reply that never came keeps the picker's.
            replacementMessage = (error as? EngineClient.Rejected)?.data.text ?? replacementProblem
            throw error
        }
    }

    var savedCondition: PickerLibraryCondition? {
        guard let saved else { return nil }
        if let library = opened?.libraries.first {
            if let file = saved.file, library.isFile(at: URL(fileURLWithPath: file)) {
                return library.condition
            }
            if saved.file == nil, sessionFile == nil, library.kind == .zotero {
                return library.condition
            }
        }
        return saved.missing ? .missing : nil
    }

    var missingFile: URL? {
        guard savedCondition == .missing else { return nil }
        return saved?.file.map(URL.init(fileURLWithPath:))
    }
}

private extension PickerLibrary {
    func isFile(at url: URL) -> Bool {
        file.map { URL(fileURLWithPath: $0).standardizedFileURL } == url.standardizedFileURL
    }
}
