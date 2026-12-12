import Foundation

/// One Obsidian vault as `ibis obsidian status` lists it.
struct ObsidianVault: Decodable, Hashable, Identifiable, Sendable {
    let path: String
    /// Obsidian has it open; the command leaves the key out when it does not.
    var open: Bool?
    let installed: Bool
    /// Its plugin files are this Ibis's.
    let current: Bool
    /// The vault's list of community plugins turned on names Ibis.
    let enabled: Bool

    var id: String { path }
    /// Shown by its folder's name; the full path is the row's help.
    var name: String { URL(fileURLWithPath: path).lastPathComponent }

    /// What the row says: an old plugin waits for an update, and a plugin
    /// Obsidian has turned off says so, so the switch never claims more than is true.
    var state: PickerWord {
        if !installed { return .settingsObsidianVaultOff }
        if !current { return .settingsObsidianVaultOutdated }
        return enabled ? .settingsObsidianVaultOn : .settingsObsidianVaultDisabled
    }
}

/// The Ibis plugin in Obsidian's vaults: the bundled `ibis obsidian` installs it,
/// as Settings does the Word add-in, so nobody needs a terminal. At launch the app
/// brings every installed copy up to date in the background, without asking.
///
/// Reading a vault can make macOS ask for its folder (Documents, Desktop or
/// iCloud Drive), so the vaults are read only where the person looks for them:
/// the Citing pane, Welcome's Office step, and at launch only once Ibis has set
/// up a vault. Whether Obsidian lists vaults at all comes from Obsidian's own
/// settings file, which is outside every vault.
@MainActor
final class ObsidianPane: ObservableObject {
    static let shared = ObsidianPane()

    struct Outcome: Sendable {
        let status: Int32
        let output: Data
        let errors: Data
    }

    typealias Runner = @Sendable ([String]) async -> Outcome

    /// What happened to one vault last: set up, so it must be reopened, or the command's sentence.
    enum Note: Equatable {
        case reopen
        case failed(String)
    }

    /// Obsidian's vaults, newest first. Settings and Welcome show nothing while it is empty.
    @Published private(set) var vaults: [ObsidianVault] = []
    /// The vault being set up or removed, or every vault while an update runs.
    @Published private(set) var working: Working?
    @Published private(set) var notes: [String: Note] = [:]
    /// Obsidian's own list names a vault; read without opening any vault.
    @Published private(set) var listed = false
    /// The vault status has answered at least once, so an empty list means none were found.
    @Published private(set) var checked = false

    enum Working: Equatable {
        case vault(String)
        case all
    }

    private var runner: Runner?
    /// Obsidian's own settings folder; nil reads the person's. Tests and review name an invented one.
    private let profile: URL?
    private let defaults: PreferenceStore
    /// Set while some vault has the plugin, as the last listing showed; launch updates only then.
    static let setUpKey = "obsidianPluginSetUp"

    init(profile: URL? = nil, defaults: PreferenceStore = UserDefaults.standard, runner: Runner? = nil) {
        self.profile = profile
        self.defaults = defaults
        self.runner = runner
    }

    /// Hidden entirely when Obsidian lists no vaults on this Mac.
    var shows: Bool { !vaults.isEmpty }

    /// At launch: once Ibis has set up a vault, update every vault that has the plugin,
    /// which also lists them. A fresh install reads no vault. Runs off the main thread
    /// and never asks anything; a failure stays quiet.
    /// `environment` adds to the command's own; tests point it at an invented settings folder.
    func start(binary: URL, environment: [String: String] = [:]) {
        start(runner: Self.process(binary, environment: environment))
    }

    func start(runner: @escaping Runner) {
        self.runner = runner
        if defaults.integer(forKey: Self.setUpKey) != 0 { update(quietly: true) }
    }

    /// Reads whether Obsidian lists any vault from its own `obsidian.json`, without
    /// touching a vault. Only once started, so tests never read the person's file.
    func look() {
        guard runner != nil else { return }
        let folder = profile ?? FileManager.default.homeDirectoryForCurrentUser
            .appendingPathComponent("Library/Application Support/obsidian")
        listed = Self.listsVaults(try? Data(contentsOf: folder.appendingPathComponent("obsidian.json")))
    }

    nonisolated static func listsVaults(_ settings: Data?) -> Bool {
        guard let settings, let root = try? JSONSerialization.jsonObject(with: settings) as? [String: Any],
              let vaults = root["vaults"] as? [String: Any] else { return false }
        return !vaults.isEmpty
    }

    func refresh() {
        guard working == nil, runner != nil else { return }
        run(["status"]) { [weak self] outcome in
            guard let self, self.working == nil else { return }
            self.checked = true
            self.list(outcome)
        }
    }

    /// Brings an out-of-date plugin up to date, in every vault that has one.
    func update() { update(quietly: false) }

    /// On installs the plugin and turns it on; off takes it out, keeping its settings.
    func set(_ vault: ObsidianVault, on: Bool) {
        guard working == nil, runner != nil else { return }
        working = .vault(vault.path)
        notes[vault.path] = nil
        run([on ? "setup" : "remove", "--vault", vault.path]) { [weak self] outcome in
            guard let self else { return }
            self.working = nil
            if outcome.status == 0 {
                self.notes[vault.path] = on ? .reopen : nil
                if on { self.defaults.set(1, forKey: Self.setUpKey) }
            } else {
                self.notes[vault.path] = .failed(Self.failure(outcome.errors))
            }
            self.refresh()
        }
    }

    /// Review captures show invented vaults and never run the command.
    func showForReview(_ vaults: [ObsidianVault], notes: [String: Note] = [:]) {
        runner = nil
        self.vaults = vaults
        self.notes = notes
        listed = !vaults.isEmpty
        checked = true
    }

    private func update(quietly: Bool) {
        guard working == nil, runner != nil else { return }
        working = .all
        run(["update"]) { [weak self] outcome in
            guard let self else { return }
            self.working = nil
            if outcome.status == 0 {
                self.list(outcome)
            } else {
                // At launch a failure stays quiet and reads nothing more.
                guard !quietly else { return }
                let failure = Note.failed(Self.failure(outcome.errors))
                for vault in self.vaults where vault.installed && !vault.current { self.notes[vault.path] = failure }
                self.refresh()
            }
        }
    }

    private func list(_ outcome: Outcome) {
        guard outcome.status == 0, let vaults = Self.vaults(from: outcome.output) else { return }
        self.vaults = vaults
        if !vaults.isEmpty { listed = true }
        // Launch updates while some vault has the plugin: set by a setup, cleared with the last removal.
        if vaults.contains(where: \.installed) {
            defaults.set(1, forKey: Self.setUpKey)
        } else {
            defaults.removeObject(forKey: Self.setUpKey)
        }
    }

    private struct Status: Decodable {
        let vaults: [ObsidianVault]
    }

    /// `{"vaults": [...]}`, as `ibis --json obsidian status` and `update` print it.
    nonisolated static func vaults(from output: Data) -> [ObsidianVault]? {
        (try? JSONDecoder().decode(Status.self, from: output))?.vaults
    }

    /// The command's own sentence, without the program's name in front.
    /// What went wrong, in the interface language, with the command's own reason beneath it.
    /// The command line words its reasons in English (decision 0080), so they stay a detail.
    nonisolated static func failure(_ errors: Data) -> String {
        let reason = String(decoding: errors, as: UTF8.self).split(whereSeparator: \.isNewline).last
            .map { String($0.hasPrefix("ibis: ") ? $0.dropFirst(6) : $0) }
        return ([PickerWords.text(.settingsObsidianFailed)] + (reason.map { [$0] } ?? [])).joined(separator: "\n")
    }

    private func run(_ arguments: [String], answer: @escaping @MainActor (Outcome) -> Void) {
        guard let runner else { return }
        let command = ["--json", "obsidian"] + (profile.map { ["--obsidian-profile", $0.path] } ?? []) + arguments
        Task {
            let outcome = await runner(command)
            answer(outcome)
        }
    }

    /// Runs the bundled command off the main thread.
    private static func process(_ binary: URL, environment: [String: String]) -> Runner {
        { arguments in
            await withCheckedContinuation { done in
                DispatchQueue.global(qos: .utility).async {
                    let process = Process()
                    let output = Pipe()
                    let errors = Pipe()
                    process.executableURL = binary
                    process.arguments = arguments
                    if !environment.isEmpty {
                        process.environment = ProcessInfo.processInfo.environment.merging(environment) { $1 }
                    }
                    process.standardInput = FileHandle.nullDevice
                    process.standardOutput = output
                    process.standardError = errors
                    guard (try? process.run()) != nil else {
                        done.resume(returning: Outcome(status: -1, output: Data(), errors: Data()))
                        return
                    }
                    let written = output.fileHandleForReading.readDataToEndOfFile()
                    let said = errors.fileHandleForReading.readDataToEndOfFile()
                    process.waitUntilExit()
                    done.resume(returning: Outcome(status: process.terminationStatus, output: written, errors: said))
                }
            }
        }
    }
}
