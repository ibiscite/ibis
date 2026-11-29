// Installed-nightly diagnostic for a disposable macOS CI desktop.
import AppKit
import Darwin

struct Unavailable: Error {
    let reason: String
    init(_ reason: String) { self.reason = reason }
}

func fixture(in directory: URL) throws -> URL {
    let library = directory.appendingPathComponent("synthetic.bib")
    let topics = ["Mapping invented tidal stations", "Mesures fictives du littoral", "架空の潮位観測", "قياسات مدّ اصطناعية"]
    let abstract = String(repeating: "The simulated stations track tidal changes over a synthetic year. Each series is compared with a control set using the same sampling schedule. ", count: 5)
    let records = (0..<10_000).map { index in
        let authors = (0..<12).map { "Example\((index + $0) % 5000), Avery" }.joined(separator: " and ")
        return """
        @article{synthetic\(index), title={\(topics[index % topics.count]) \(index)},
        author={\(authors)}, year={\(1950 + index % 75)}, journal={Invented Letters},
        pages={1--20}, abstract={\(abstract)}}
        """
    }
    try records.joined(separator: "\n").write(to: library, atomically: true, encoding: .utf8)
    return library
}

func executablePath(_ pid: pid_t) -> URL? {
    var path = [CChar](repeating: 0, count: 4 * Int(MAXPATHLEN))
    guard proc_pidpath(pid, &path, UInt32(path.count)) > 0 else { return nil }
    let bytes = path.prefix { $0 != 0 }.map(UInt8.init(bitPattern:))
    return URL(fileURLWithPath: String(decoding: bytes, as: UTF8.self)).resolvingSymlinksInPath()
}

func enginePeer(in workspace: URL, bundledEngine: URL) throws -> pid_t {
    let runtime = workspace.appendingPathComponent("ibis-\(geteuid())")
    var directory = stat()
    guard lstat(runtime.path, &directory) == 0, directory.st_uid == geteuid(),
          directory.st_mode & mode_t(S_IFMT) == mode_t(S_IFDIR), directory.st_mode & 0o077 == 0 else {
        throw Unavailable("the native app did not start an engine in its private runtime directory")
    }
    let entries = try FileManager.default.contentsOfDirectory(at: runtime, includingPropertiesForKeys: nil)
    let sockets = entries.filter { $0.pathExtension == "sock" }
    guard let endpoint = sockets.first, sockets.count == 1 else {
        throw Unavailable("the private profile does not have exactly one engine socket")
    }
    var info = stat()
    guard lstat(endpoint.path, &info) == 0, info.st_uid == geteuid(),
          info.st_mode & mode_t(S_IFMT) == mode_t(S_IFSOCK) else {
        throw Unavailable("the private engine endpoint is not an owned socket")
    }

    var address = sockaddr_un()
    address.sun_family = sa_family_t(AF_UNIX)
    address.sun_len = UInt8(MemoryLayout<sockaddr_un>.size)
    let name = endpoint.path.utf8CString
    guard name.count <= MemoryLayout.size(ofValue: address.sun_path) else {
        throw Unavailable("the private engine socket path is too long")
    }
    withUnsafeMutableBytes(of: &address.sun_path) { bytes in
        bytes.copyBytes(from: name.map(UInt8.init(bitPattern:)))
    }
    let connection = socket(AF_UNIX, SOCK_STREAM, 0)
    guard connection >= 0 else { throw Unavailable("the private engine socket could not be opened") }
    defer { close(connection) }
    let connected = withUnsafePointer(to: &address) { pointer in
        pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) {
            connect(connection, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
        }
    }
    var uid: uid_t = 0, gid: gid_t = 0
    var pid: pid_t = 0
    var length = socklen_t(MemoryLayout<pid_t>.size)
    guard connected == 0, getpeereid(connection, &uid, &gid) == 0, uid == geteuid(),
          getsockopt(connection, SOL_LOCAL, LOCAL_PEERPID, &pid, &length) == 0,
          length == MemoryLayout<pid_t>.size, pid > 1 else {
        throw Unavailable("the private engine socket did not identify its peer")
    }
    guard executablePath(pid) == bundledEngine else {
        throw Unavailable("the private engine peer is not the staged bundle's executable")
    }
    return pid
}

func usage(_ pid: pid_t) throws -> rusage_info_v2 {
    var info = rusage_info_v2()
    let status = withUnsafeMutablePointer(to: &info) { pointer in
        pointer.withMemoryRebound(to: rusage_info_t?.self, capacity: 1) {
            proc_pid_rusage(pid, RUSAGE_INFO_V2, $0)
        }
    }
    guard status == 0 else { throw Unavailable("a process's kernel resource counters could not be read") }
    return info
}

func tool(_ path: String, _ arguments: [String], environment: [String: String] = [:]) -> String? {
    guard FileManager.default.isExecutableFile(atPath: path) else { return nil }
    let child = Process(), output = Pipe()
    child.executableURL = URL(fileURLWithPath: path)
    child.arguments = arguments
    child.standardOutput = output
    child.standardError = FileHandle.nullDevice
    child.environment = environment.merging(["LC_ALL": "C"]) { _, value in value }
    do { try child.run() } catch { return nil }
    let timeout = DispatchWorkItem { if child.isRunning { kill(child.processIdentifier, SIGKILL) } }
    DispatchQueue.global().asyncAfter(deadline: .now() + 5, execute: timeout)
    let data = output.fileHandleForReading.readDataToEndOfFile()
    child.waitUntilExit()
    timeout.cancel()
    return child.terminationStatus == 0 ? String(data: data, encoding: .utf8) : nil
}

struct PickerObservation: Decodable {
    let onscreen: [String]
    let label: String
    let value: String
    let system_pid: pid_t

    var visible: Bool { onscreen.contains("Ibis, citation picker") }
}

struct SearchObservation: Decodable {
    let strings: [String]
}

struct InputReceipt: Decodable {
    let posted: Bool
}

func observation<T: Decodable>(_ driver: String, _ arguments: [String]) throws -> T {
    guard let output = tool(driver, arguments),
          let value = try? JSONDecoder().decode(T.self, from: Data(output.utf8)) else {
        throw Unavailable("the installed picker could not be observed")
    }
    return value
}

@MainActor func waitFor(_ reason: String, _ ready: () throws -> Bool) async throws {
    let clock = ContinuousClock()
    let deadline = clock.now + .seconds(15)
    repeat {
        if try ready() { return }
        try await Task.sleep(for: .milliseconds(100))
    } while clock.now < deadline
    throw Unavailable(reason)
}

func pickerVisible(_ pid: pid_t) throws -> Bool {
    guard let windows = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]] else {
        throw Unavailable("WindowServer did not report staged picker visibility")
    }
    return windows.contains { window in
        window[kCGWindowOwnerPID as String] as? Int == Int(pid) &&
            window[kCGWindowName as String] as? String == "Ibis, citation picker"
    }
}

@MainActor func waitWhileHidden(for duration: Duration, _ stillHidden: () throws -> Bool) async throws -> Double {
    let clock = ContinuousClock()
    let began = clock.now
    let deadline = began + duration
    repeat {
        try await Task.sleep(until: min(clock.now + .seconds(1), deadline), clock: clock)
        guard try stillHidden() else {
            throw Unavailable("the staged picker became visible during the idle sample")
        }
    } while clock.now < deadline
    let elapsed = (clock.now - began).components
    return Double(elapsed.seconds) + Double(elapsed.attoseconds) / 1e18
}

@MainActor func measure(bundle: Bundle, workspace: URL, driver: String) async throws -> String {
    let identifier = "com.ibiscite.ibis.native"
    guard bundle.bundleIdentifier == identifier,
          let executable = bundle.executableURL?.resolvingSymlinksInPath(),
          executable.lastPathComponent == "IbisNative" else {
        throw Unavailable("the staged app is not native Mac Nightly")
    }
    guard NSRunningApplication.runningApplications(withBundleIdentifier: identifier).isEmpty else {
        throw Unavailable("a native Ibis app is already running")
    }
    let embeddedCLI = bundle.bundleURL.appendingPathComponent("Contents/MacOS/ibis").resolvingSymlinksInPath()
    let library = try fixture(in: workspace)
    let configuration = workspace.appendingPathComponent("profile")
    let profile = configuration.appendingPathComponent(identifier)
    try FileManager.default.createDirectory(at: profile, withIntermediateDirectories: true)
    try #"{"schema_version":2,"update_checks":false}"#.write(
        to: profile.appendingPathComponent("settings.json"), atomically: true, encoding: .utf8)

    let environment = ["IBIS_CONFIG_DIR": configuration.path, "TMPDIR": workspace.path]
    let launch = NSWorkspace.OpenConfiguration()
    launch.environment = environment
    launch.arguments = ["--file", library.path, "--show"]
    launch.addsToRecentItems = false
    launch.allowsRunningApplicationSubstitution = false
    launch.promptsUserIfNeeded = false
    let app = try await NSWorkspace.shared.openApplication(at: bundle.bundleURL, configuration: launch)
    let pid = app.processIdentifier
    func engineIdentity() throws -> (pid: pid_t, started: UInt64) {
        let engine = try enginePeer(in: workspace, bundledEngine: embeddedCLI)
        return (engine, try usage(engine).ri_proc_start_abstime)
    }
    var ownedEngine: (pid: pid_t, started: UInt64)?
    defer {
        // Search or AX setup can fail after the private daemon has already started.
        let cleanupEngine = ownedEngine ?? (try? engineIdentity())
        if !app.isTerminated, executablePath(pid) == executable { _ = app.forceTerminate() }
        if let engine = cleanupEngine, executablePath(engine.pid) == embeddedCLI,
           (try? usage(engine.pid).ri_proc_start_abstime) == engine.started {
            Darwin.kill(engine.pid, SIGTERM)
        }
    }
    guard executablePath(pid) == executable else { throw Unavailable("Launch Services did not start the staged app") }
    func picker() throws -> PickerObservation {
        guard executablePath(pid) == executable else { throw Unavailable("the staged native app exited") }
        return try observation(driver, ["picker", String(pid)])
    }
    func hasSearchFocus(_ state: PickerObservation) -> Bool {
        state.visible && state.system_pid == pid && state.label == "Search references"
    }
    let query = "tidal stations 1236"
    let expected = "Mapping invented tidal stations 1236"
    try await waitFor("the staged picker did not keep keyboard focus for the invented search") {
        guard hasSearchFocus(try picker()) else { return false }
        let input: InputReceipt = try observation(driver, ["picker-type", String(pid), bundle.bundleURL.path, query])
        return input.posted
    }
    try await waitFor("the staged picker did not receive the invented query") {
        let state = try picker()
        return hasSearchFocus(state) && state.value == query
    }
    try await waitFor("the invented search did not show the expected result") {
        let result: SearchObservation = try observation(driver, ["strings", String(pid)])
        return result.strings.joined(separator: " ").contains(expected)
    }

    let engine = try engineIdentity()
    ownedEngine = engine
    guard try pickerVisible(pid) else {
        throw Unavailable("WindowServer could not identify the visible staged picker before hiding")
    }
    guard let response = tool(embeddedCLI.path, ["toggle", "--app", bundle.bundleURL.path, "--json"], environment: environment),
          let receipt = try? JSONDecoder().decode(ToggleReceipt.self, from: Data(response.utf8)),
          receipt.ok, receipt.data.toggled else {
        throw Unavailable("the staged picker did not acknowledge the hide toggle")
    }
    try await waitFor("the staged picker stayed visible after the hide toggle") { try !pickerVisible(pid) }

    let measured = [pid, engine.pid]
    let begin = try measured.map(usage)
    let seconds = try await waitWhileHidden(for: .seconds(240)) {
        guard !app.isTerminated else { throw Unavailable("the staged native app exited during the idle sample") }
        return try !pickerVisible(pid)
    }
    let end = try measured.map(usage)
    guard try enginePeer(in: workspace, bundledEngine: embeddedCLI) == engine.pid,
          begin[1].ri_proc_start_abstime == engine.started,
          zip(begin, end).allSatisfy({ before, after in
              before.ri_proc_start_abstime == after.ri_proc_start_abstime &&
                  before.ri_interrupt_wkups <= after.ri_interrupt_wkups
          }) else {
        throw Unavailable("the native shell or engine changed during the idle sample")
    }

    let mib = end.reduce(0.0) { $0 + Double($1.ri_phys_footprint) } / 1_048_576
    let wakeups = zip(begin, end).reduce(UInt64(0)) {
        $0 + ($1.1.ri_interrupt_wkups - $1.0.ri_interrupt_wkups)
    }
    return String(format: "After 4 minutes idle with the 10,000-reference fixture, %.1f MiB physical footprint across the native shell and bundled Rust engine (%@, 200 MiB budget, proc_pid_rusage). %.2f interrupt wake-ups/s (%@, ri_interrupt_wkups, 1/s budget). The picker was hidden at each one-second check.",
                  mib, mib <= 200 ? "within" : "over", Double(wakeups) / seconds,
                  Double(wakeups) <= seconds ? "within" : "over")
}

struct ToggleReceipt: Decodable {
    struct Data: Decodable { let toggled: Bool }
    let ok: Bool
    let data: Data
}

// A stalled Launch Services request cannot consume the qualification deadline.
DispatchQueue.global().asyncAfter(deadline: .now() + 360) { exit(1) }
var identity = ""
do {
    let arguments = CommandLine.arguments
    guard arguments.count == 5,
          let bundle = Bundle(url: URL(fileURLWithPath: arguments[1])),
          let version = bundle.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String,
          version.range(of: #"^[0-9A-Za-z.+-]{1,64}$"#, options: .regularExpression) != nil,
          arguments[4].range(of: #"^[0-9a-f]{64}$"#, options: .regularExpression) != nil else {
        throw Unavailable("the staged package version or disk image digest is missing")
    }
    identity = "Native Nightly \(version), DMG SHA-256 \(arguments[4]). "
    let workspace = URL(fileURLWithPath: arguments[2]).resolvingSymlinksInPath()
    print(identity + (try await measure(bundle: bundle, workspace: workspace, driver: arguments[3])))
} catch let error as Unavailable {
    print("\(identity)Unavailable (\(error.reason)).")
} catch {
    print("\(identity)Unavailable (could not set up or launch the native measurement).")
}
