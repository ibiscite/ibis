import Combine
import Foundation

/// The saved source, the picker's last engine observation and the shared chooser result.
@MainActor
final class LibrarySources: ObservableObject {
    @Published private(set) var saved: SettingsLibrary?
    @Published private(set) var sessionFile: URL?
    @Published private(set) var opened: PickerOpenResult?
    @Published private(set) var isReplacing = false
    @Published private(set) var replacementProblem: String?
    private(set) var hasSavedSnapshot = false

    init(sessionFile: URL? = nil) {
        self.sessionFile = sessionFile
    }

    func read(_ source: SettingsLibrary?) {
        // A newer existence check can disprove the last opening's condition.
        // A present file still needs an opening to confirm that it can be read.
        if let source, let file = source.file, let library = opened?.libraries.first,
           library.isFile(at: URL(fileURLWithPath: file)), (library.condition == .missing) != source.missing {
            opened = nil
        }
        guard !hasSavedSnapshot || saved != source else { return }
        hasSavedSnapshot = true
        saved = source
    }

    func confirmOpening(_ result: PickerOpenResult) { opened = result }

    func beginReplacement() {
        isReplacing = true
        replacementProblem = nil
    }

    func finishReplacement() { isReplacing = false }

    func rejectReplacement(_ error: Error) { replacementProblem = pickerError(error) }

    func confirmReplacement(_ source: SettingsLibrary?) {
        sessionFile = nil
        opened = nil
        read(source)
        replacementProblem = nil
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

    var sessionLibrary: PickerLibrary? {
        guard let sessionFile, let library = opened?.libraries.first, library.isFile(at: sessionFile) else { return nil }
        return library
    }

    var sessionCondition: PickerLibraryCondition? {
        if let sessionLibrary { return sessionLibrary.condition }
        if saved?.missing == true, let file = saved?.file,
           URL(fileURLWithPath: file).standardizedFileURL == sessionFile?.standardizedFileURL {
            return .missing
        }
        return nil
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
