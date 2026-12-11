import Foundation
import XCTest
@testable import IbisNative

/// The Obsidian rows run `ibis obsidian` only against invented vaults: every
/// pane here names its own Obsidian profile, so the person's vaults are never read.
final class ObsidianPaneTests: XCTestCase {
    /// The commands a pane ran, and the answers it gets; read from the test as they happen.
    private final class Commands: @unchecked Sendable {
        private let lock = NSLock()
        private var commands: [[String]] = []
        private var answers: [String: ObsidianPane.Outcome] = [:]
        private var holding = false
        private var held: CheckedContinuation<Void, Never>?

        var ran: [[String]] { lock.withLock { commands } }
        func answer(_ subcommand: String, _ outcome: ObsidianPane.Outcome) { lock.withLock { answers[subcommand] = outcome } }
        func hold() { lock.withLock { holding = true } }
        func release() {
            let waiting = lock.withLock { () -> CheckedContinuation<Void, Never>? in
                holding = false
                defer { held = nil }
                return held
            }
            waiting?.resume()
        }

        func run(_ arguments: [String]) async -> ObsidianPane.Outcome {
            let waits = lock.withLock { commands.append(arguments); return holding }
            if waits {
                await withCheckedContinuation { continuation in
                    let resume = lock.withLock { () -> Bool in
                        if holding { held = continuation; return false }
                        return true
                    }
                    if resume { continuation.resume() }
                }
            }
            let subcommand = arguments.first { ["status", "update", "setup", "remove"].contains($0) } ?? ""
            return lock.withLock { answers[subcommand] }
                ?? ObsidianPane.Outcome(status: 0, output: Data(#"{"vaults":[]}"#.utf8), errors: Data())
        }
    }

    private static let profile = URL(fileURLWithPath: "/invented/obsidian")

    private static func listing(_ json: String) -> ObsidianPane.Outcome {
        ObsidianPane.Outcome(status: 0, output: Data(json.utf8), errors: Data())
    }

    private static let twoVaults = listing("""
    {"vaults":[{"current":true,"enabled":false,"installed":true,"open":true,"path":"/invented/Field Notes"},
               {"current":false,"enabled":false,"installed":false,"path":"/invented/Thesis"}]}
    """)

    func testStatusListsEachVaultByItsFolderAndState() throws {
        let json = """
        {"vaults":[{"current":true,"enabled":true,"installed":true,"open":true,"path":"/invented/Field Notes"},
                   {"current":false,"enabled":true,"installed":true,"path":"/invented/Thesis"},
                   {"current":true,"enabled":false,"installed":true,"path":"/invented/Reading Log"},
                   {"current":false,"enabled":false,"installed":false,"path":"/invented/Recipes"}]}
        """
        let vaults = try XCTUnwrap(ObsidianPane.vaults(from: Data(json.utf8)))
        XCTAssertEqual(vaults.map(\.name), ["Field Notes", "Thesis", "Reading Log", "Recipes"])
        XCTAssertEqual(vaults.map(\.open), [true, nil, nil, nil], "open is left out when Obsidian has the vault closed")
        XCTAssertEqual(vaults.map(\.state), [.settingsObsidianVaultOn, .settingsObsidianVaultOutdated,
                                             .settingsObsidianVaultDisabled, .settingsObsidianVaultOff])
        XCTAssertNil(ObsidianPane.vaults(from: Data("ibis: not JSON".utf8)))
        XCTAssertEqual(ObsidianPane.failure(Data("warning\nibis: /invented is not an Obsidian vault.\n".utf8)),
                       PickerWords.text(.settingsObsidianFailed) + "\n/invented is not an Obsidian vault.")
        XCTAssertEqual(ObsidianPane.failure(Data()), PickerWords.text(.settingsObsidianFailed))
    }

    @MainActor
    func testObsidianIsHiddenWhileItListsNoVaults() async throws {
        let commands = Commands()
        let pane = ObsidianPane(profile: Self.profile, defaults: TestDefaults()) { await commands.run($0) }
        pane.refresh()
        try await eventually { commands.ran.count == 1 }
        await Task.yield()
        XCTAssertFalse(pane.shows)

        commands.answer("status", Self.twoVaults)
        pane.refresh()
        try await eventually { pane.shows }
        XCTAssertEqual(pane.vaults.map(\.name), ["Field Notes", "Thesis"])

        commands.answer("status", Self.listing(#"{"vaults":[]}"#))
        pane.refresh()
        try await eventually { !pane.shows }
    }

    @MainActor
    func testTheSwitchSetsUpOrRemovesThatVault() async throws {
        let commands = Commands()
        commands.answer("status", Self.twoVaults)
        let pane = ObsidianPane(profile: Self.profile, defaults: TestDefaults()) { await commands.run($0) }
        pane.refresh()
        try await eventually { pane.vaults.count == 2 }
        let thesis = pane.vaults[1]

        pane.set(thesis, on: true)
        XCTAssertEqual(pane.working, .vault("/invented/Thesis"))
        try await eventually { pane.working == nil && pane.notes[thesis.path] == .reopen }
        let setup = commands.ran[1]
        XCTAssertEqual(setup, ["--json", "obsidian", "--obsidian-profile", "/invented/obsidian",
                               "setup", "--vault", "/invented/Thesis"])
        try await eventually { commands.ran.last?.last == "status" }

        let notes = pane.vaults[0]
        pane.set(notes, on: false)
        try await eventually { pane.working == nil && pane.notes[notes.path] == nil }
        let remove = commands.ran.first { $0.contains("remove") }
        XCTAssertEqual(remove, ["--json", "obsidian", "--obsidian-profile", "/invented/obsidian",
                                "remove", "--vault", "/invented/Field Notes"])

        // A refusal shows the command's own sentence on that vault.
        commands.answer("setup", ObsidianPane.Outcome(
            status: 3, output: Data(), errors: Data("ibis: Ibis could not write its plugin into /invented/Thesis.\n".utf8)))
        pane.set(thesis, on: true)
        try await eventually { pane.notes[thesis.path] == .failed(PickerWords.text(.settingsObsidianFailed) + "\nIbis could not write its plugin into /invented/Thesis.") }
    }

    /// A fresh install reads no vault at launch, so macOS never asks for a vault's folder;
    /// a setup lets later launches update, and listing no plugin anywhere stops them again.
    @MainActor
    func testLaunchReadsVaultsOnlyOnceIbisHasSetOneUp() async throws {
        let commands = Commands()
        let defaults = TestDefaults()
        let fresh = ObsidianPane(profile: Self.profile, defaults: defaults)
        fresh.start { await commands.run($0) }
        XCTAssertNil(fresh.working)
        try await Task.sleep(for: .milliseconds(50))
        XCTAssertEqual(commands.ran, [], "a fresh install runs nothing at launch")

        let thesis = ObsidianVault(path: "/invented/Thesis", installed: false, current: false, enabled: false)
        commands.answer("status", Self.listing(
            #"{"vaults":[{"current":true,"enabled":true,"installed":true,"path":"/invented/Thesis"}]}"#))
        fresh.set(thesis, on: true)
        try await eventually { fresh.notes[thesis.path] == .reopen && fresh.vaults.first?.installed == true }
        XCTAssertEqual(defaults.integer(forKey: ObsidianPane.setUpKey), 1)

        let later = ObsidianPane(profile: Self.profile, defaults: defaults)
        later.start { await commands.run($0) }
        XCTAssertEqual(later.working, .all)
        try await eventually { later.working == nil }
        XCTAssertEqual(commands.ran.last?.last, "update")
        // That update listed no vault with the plugin: the next launch reads nothing again.
        XCTAssertEqual(defaults.integer(forKey: ObsidianPane.setUpKey), 0)
    }

    /// Whether Welcome offers Obsidian comes from Obsidian's own list, never from a vault.
    func testObsidiansOwnListSaysWhetherItHasVaults() {
        XCTAssertTrue(ObsidianPane.listsVaults(Data(#"{"vaults":{"a1":{"path":"/invented/Notes","ts":1}}}"#.utf8)))
        XCTAssertFalse(ObsidianPane.listsVaults(Data(#"{"vaults":{}}"#.utf8)))
        XCTAssertFalse(ObsidianPane.listsVaults(Data("not json".utf8)))
        XCTAssertFalse(ObsidianPane.listsVaults(nil))
    }

    /// Launch starts the update and goes on: the command answers later, off the main thread.
    @MainActor
    func testTheLaunchUpdateDoesNotWaitForTheCommand() async throws {
        let commands = Commands()
        commands.hold()
        commands.answer("update", Self.twoVaults)
        let defaults = TestDefaults()
        defaults.set(1, forKey: ObsidianPane.setUpKey)
        let pane = ObsidianPane(profile: Self.profile, defaults: defaults)
        pane.start { await commands.run($0) }
        XCTAssertEqual(pane.working, .all, "start returns while the update still runs")
        try await eventually { commands.ran.count == 1 }
        let update = commands.ran.first
        XCTAssertEqual(update, ["--json", "obsidian", "--obsidian-profile", "/invented/obsidian", "update"])
        XCTAssertFalse(pane.shows)
        // The main actor is free meanwhile; a second command waits its turn.
        pane.refresh()
        let ran = commands.ran.count
        XCTAssertEqual(ran, 1)

        commands.release()
        try await eventually { pane.working == nil && pane.vaults.count == 2 }
    }

    /// The bundled command against an invented profile and vault in the test's own folder.
    @MainActor
    func testTheCommandInstallsAndRemovesThePluginInAnInventedVault() async throws {
        let fixture = try Fixture()
        let profile = fixture.root.appendingPathComponent("Obsidian")
        let vault = fixture.root.appendingPathComponent("Invented Vault")
        let manager = FileManager.default
        try manager.createDirectory(at: profile, withIntermediateDirectories: true)
        try manager.createDirectory(at: vault.appendingPathComponent(".obsidian"), withIntermediateDirectories: true)
        let list = ["vaults": ["invented": ["path": vault.path, "ts": 1, "open": true]]]
        try JSONSerialization.data(withJSONObject: list).write(to: profile.appendingPathComponent("obsidian.json"))

        let defaults = TestDefaults()
        let pane = ObsidianPane(profile: profile, defaults: defaults)
        // The command reads the test's own settings, never the machine's vaults.
        pane.start(binary: fixture.binary, environment: ["IBIS_CONFIG_DIR": fixture.configuration.path])
        XCTAssertNil(pane.working, "a fresh install reads no vault at launch")
        pane.look()
        XCTAssertTrue(pane.listed, "Obsidian's own list names the vault")
        pane.refresh()
        try await eventually { pane.working == nil && pane.vaults.count == 1 }
        XCTAssertEqual(pane.vaults.first?.name, "Invented Vault")
        XCTAssertEqual(pane.vaults.first?.installed, false)

        pane.set(try XCTUnwrap(pane.vaults.first), on: true)
        try await eventually { pane.working == nil && pane.vaults.first?.installed == true }
        let installed = try XCTUnwrap(pane.vaults.first)
        XCTAssertTrue(installed.current && installed.enabled)
        XCTAssertEqual(pane.notes[vault.path], .reopen)
        let plugin = vault.appendingPathComponent(".obsidian/plugins/ibis")
        XCTAssertTrue(manager.fileExists(atPath: plugin.appendingPathComponent("main.js").path))
        XCTAssertEqual(defaults.integer(forKey: ObsidianPane.setUpKey), 1)

        // The next launch updates in the background and returns at once.
        let relaunched = ObsidianPane(profile: profile, defaults: defaults)
        relaunched.start(binary: fixture.binary)
        XCTAssertEqual(relaunched.working, .all, "launch returns while the update still runs")
        try await eventually { relaunched.working == nil && relaunched.vaults.first?.installed == true }

        pane.set(installed, on: false)
        try await eventually { pane.working == nil && pane.vaults.first?.installed == false }
        XCTAssertFalse(manager.fileExists(atPath: plugin.appendingPathComponent("main.js").path))
        XCTAssertEqual(defaults.integer(forKey: ObsidianPane.setUpKey), 0, "the last removal stops the launch update")

        // A folder that stopped being a vault keeps the command's reason.
        let gone = ObsidianVault(path: fixture.root.appendingPathComponent("Not a Vault").path,
                                 installed: false, current: false, enabled: false)
        pane.set(gone, on: true)
        try await eventually { pane.working == nil && pane.notes[gone.path] != nil }
        guard case let .failed(message) = pane.notes[gone.path] else { return XCTFail("expected the command's reason") }
        XCTAssertTrue(message.hasSuffix("is not an Obsidian vault: it has no .obsidian folder."), message)
    }
}
