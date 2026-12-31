import AppKit

@MainActor
final class AppUpdates {
    static let notificationID = "ibis.update"
    private let picker: () -> (CitationWindow, SceneDriver)?
    private let isIdle: () -> Bool
    private let showForm: () -> Bool

    /// `isIdle` says nobody is working in Ibis outside the picker: no Settings,
    /// Library or About window, shortcut recording or the paste permission guide.
    /// `showForm` brings an open form to the front and says whether there is one.
    init(picker: @escaping () -> (CitationWindow, SceneDriver)?, isIdle: @escaping () -> Bool, showForm: @escaping () -> Bool) {
        self.picker = picker
        self.isIdle = isIdle
        self.showForm = showForm
    }

    #if canImport(Sparkle)
    /// Sparkle writes to the preferences by itself, and a test profile shares them with the person's Ibis.
    private lazy var updater = OwnPreferences.forTests ? nil : NightlyUpdater.make(staged: StagedUpdate(canRestart: { [weak self] in
        guard let (panel, store) = self?.picker() else { return false }
        return !panel.pickerIsOpen && store.canRestartForUpdate
    }, isIdle: { [weak self] in self?.isIdle() == true }, showForm: { [weak self] in self?.showForm() == true }))

    var restarting: Bool { updater?.restarting == true }
    var canTerminate: Bool { updater?.canTerminate != false }
    /// What the updater is doing; nil in builds without Sparkle.
    var status: UpdateStatus? { updater?.status }
    var releaseNotes: NSAttributedString? { updater?.releaseNotes }
    /// The updater's state for Copy Diagnostics.
    var diagnostics: UpdateFacts? {
        guard let updater else { return nil }
        return .current(staged: updater.isStaged)
    }

    func start(engine: EngineClient) {
        updater?.start(engine: engine)
    }
    #else
    var restarting: Bool { false }
    var canTerminate: Bool { true }
    var status: UpdateStatus? { nil }
    var releaseNotes: NSAttributedString? { nil }
    var diagnostics: UpdateFacts? { nil }

    func start(engine: EngineClient) {}
    #endif
}

/// An update Sparkle has downloaded, verified and staged. Sparkle's way for an
/// app that is rarely quit is to take the immediate-installation block from
/// `updater(_:willInstallUpdateOnQuit:immediateInstallationBlock:)` and call it
/// when the app is idle; Quit still installs it. This type holds that decision
/// without Sparkle, so every build tests it.
@MainActor
final class StagedUpdate {
    /// The last updater failure, kept for diagnostics. Domain and code only:
    /// an error's message can name a path.
    struct Failure: Equatable {
        let domain: String
        let code: Int
        let date: Date
    }

    private static let failureKey = "lastUpdateFailure"
    private let restartAllowed: () -> Bool
    private let isIdle: () -> Bool
    private let showForm: () -> Bool
    private let defaults: PreferenceStore
    private let interval: TimeInterval
    private var install: (() -> Void)?
    /// The person asked for the update: it waits only for no citation in progress, not for idle.
    private var requested = false
    private var timer: Timer?
    private(set) var restarting = false
    /// Whether an update may install by itself when Ibis is idle (Keep Ibis up to date).
    var quiet = true

    /// `canRestart` says no citation is in progress; `isIdle` adds that nobody
    /// is working in Ibis at all; `showForm` brings an open form to the front.
    init(canRestart: @escaping () -> Bool, isIdle: @escaping () -> Bool, showForm: @escaping () -> Bool = { false },
         defaults: PreferenceStore = OwnPreferences.store, interval: TimeInterval = 60) {
        restartAllowed = canRestart
        self.isIdle = isIdle
        self.showForm = showForm
        self.defaults = defaults
        self.interval = interval
    }

    var isStaged: Bool { install != nil }
    var canRestart: Bool { restartAllowed() }

    /// Sparkle staged an update. Look for an idle moment after Sparkle's
    /// callback returns, then on a coarse timer while the update waits. Both run
    /// only in the run loop's default mode, so neither fires while a menu is open.
    func stage(_ install: @escaping () -> Void, requested: Bool = false) {
        self.install = install
        // Sparkle can hand over a second block after the first, as when installing needs
        // authorization: the new block waits as the first did.
        restarting = false
        self.requested = self.requested || requested
        schedule()
        RunLoop.main.perform(inModes: [.default]) { [weak self] in
            MainActor.assumeIsolated { _ = self?.installIfIdle() }
        }
    }

    /// A requested update looks every second, so it applies soon after a citation ends.
    private func schedule() {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: requested ? min(interval, 1) : interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { _ = self?.installIfIdle() }
        }
    }

    /// Restart to Update: the person chose now, so only a citation in progress holds it.
    @discardableResult
    func restartNow() -> Bool { apply(when: canRestart) }

    /// The person asked to restart: now when no citation is in progress, otherwise once none is.
    @discardableResult
    func request() -> Bool {
        let first = !requested
        requested = true
        if restartNow() { return true }
        if first, isStaged { schedule() }
        return false
    }

    @discardableResult
    func installIfIdle() -> Bool { apply(when: canRestart && (requested || (quiet && isIdle()))) }

    private func apply(when ready: Bool) -> Bool {
        guard ready, let install, !restarting else { return false }
        // What is typed in an open form is nowhere else, so the update waits for another press.
        if showForm() {
            requested = false
            schedule()
            return false
        }
        restarting = true
        stopTimer()
        install()
        return true
    }

    /// Sparkle ended the update cycle: nothing is staged any more.
    func finished(error: (any Error)?, now: Date = .now) {
        failed(error, now: now)
        install = nil
        requested = false
        restarting = false
        stopTimer()
    }

    func failed(_ error: (any Error)?, now: Date = .now) {
        guard let error = error as NSError?, !Self.isExpected(error) else { return }
        defaults.set(["domain": error.domain, "code": error.code, "date": now], forKey: Self.failureKey)
    }

    static func lastFailure(defaults: PreferenceStore = OwnPreferences.store) -> Failure? {
        guard let record = defaults.dictionary(forKey: failureKey), let domain = record["domain"] as? String,
              let code = record["code"] as? Int, let date = record["date"] as? Date else { return nil }
        return Failure(domain: domain, code: code, date: date)
    }

    private func stopTimer() {
        timer?.invalidate()
        timer = nil
    }

    /// Ibis refuses checks a person starts (`mayPerform`), and Sparkle ends a
    /// cycle with "no update" (SUNoUpdateError, 1001) or a cancelled
    /// authorization (SUInstallationCanceledError, 4007). None is a failure.
    static func isExpected(_ error: NSError) -> Bool {
        (error.domain == NSCocoaErrorDomain && error.code == NSUserCancelledError)
            || (error.domain == "SUSparkleErrorDomain" && [1001, 4007].contains(error.code))
    }
}

/// Stable or Nightly. A build's feed address names its own channel, which is the
/// default until the person picks the other in Settings.
enum FeedChannel {
    static func built(_ feed: String) -> String { feed.contains("/stable/") ? "stable" : "nightly" }

    static func feed(_ feed: String, for channel: String) -> String {
        feed.replacingOccurrences(of: "/\(built(feed))/", with: "/\(channel)/")
    }
}

/// What the updater is doing, told in the engine's Updates status words, with the
/// one thing a person can do about it. Sparkle feeds it; it holds no Sparkle type,
/// so every build tests it.
@MainActor
final class UpdateStatus: ObservableObject {
    enum Phase: Equatable {
        case idle(lastChecked: Date?)
        case checking
        case available(version: String)
        case downloading(version: String, fraction: Double?)
        case ready(version: String)
        case failed
    }

    /// What the menus show for the updater: one item, enabled when it can act.
    struct MenuEntry: Equatable {
        let title: String
        let isEnabled: Bool
        /// What a click does: the action the title names, checked again when it runs.
        var action: SettingsAction?
    }

    @Published private(set) var phase: Phase
    @Published private(set) var policyFailed = false
    @Published var updatingPolicy = false
    @Published private var committedAutomatic: Bool
    @Published private var committedChannel: String

    /// Whether Ibis downloads and installs new versions by itself.
    var automatic: Bool {
        get { committedAutomatic }
        set { if !updatingPolicy, newValue != committedAutomatic { setAutomatic(newValue) } }
    }

    /// The release channel the updater follows.
    var channel: String {
        get { committedChannel }
        set { if !updatingPolicy, newValue != committedChannel { setChannel(newValue) } }
    }

    /// Menus that show the updater rebuild when it changes.
    var changed: () -> Void = {}

    private let check: () -> Bool
    private let install: () -> Void
    private let restart: () -> Bool
    private let canRestart: () -> Bool
    private let setAutomatic: (Bool) -> Void
    private let setChannel: (String) -> Void

    /// `check` starts a check and says whether one started; `install` accepts a found
    /// update; `restart` applies a staged one when no citation is in progress.
    init(phase: Phase, automatic: Bool, check: @escaping () -> Bool, install: @escaping () -> Void,
         restart: @escaping () -> Bool, canRestart: @escaping () -> Bool, setAutomatic: @escaping (Bool) -> Void,
         channel: String = "stable", setChannel: @escaping (String) -> Void = { _ in }) {
        self.phase = phase
        self.committedAutomatic = automatic
        self.committedChannel = channel
        self.setChannel = setChannel
        self.check = check
        self.install = install
        self.restart = restart
        self.canRestart = canRestart
        self.setAutomatic = setAutomatic
    }

    func reportPolicyFailure(_ failed: Bool) {
        policyFailed = failed
        if failed, phase.version == nil { move(to: .failed) }
    }

    func applyPolicy(_ policy: UpdatesResult) {
        committedAutomatic = policy.checks
        committedChannel = policy.channel.rawValue
    }

    // MARK: What Sparkle reports

    func checking() { move(to: .checking) }

    /// A newer version: Ibis fetches it by itself when updates are automatic.
    func found(version: String, downloading: Bool) {
        if case .ready = phase { return }
        move(to: downloading ? .downloading(version: version, fraction: nil) : .available(version: version))
    }

    func progress(_ fraction: Double?) {
        guard let version = phase.version, phase != .ready(version: version) else { return }
        move(to: .downloading(version: version, fraction: fraction.map { min(max($0, 0), 1) }))
    }

    func ready(version: String) { move(to: .ready(version: version)) }

    func notFound(lastChecked: Date?) { move(to: .idle(lastChecked: lastChecked)) }

    /// A failure Sparkle reports; "no update" and a refused check are not failures.
    func failed(_ error: (any Error)?) {
        guard let error = error as NSError?, !StagedUpdate.isExpected(error) else { return }
        move(to: .failed)
    }

    /// Sparkle withdrew a found update without installing it.
    func dismissed(lastChecked: Date?) {
        if case .available = phase { move(to: .idle(lastChecked: lastChecked)) }
    }

    /// The update cycle ended. A staged update stays ready; a found one waits for Install.
    func cycleEnded(lastChecked: Date?, error: (any Error)?, staged: Bool) {
        if staged, case .ready = phase { return }
        if let error = error as NSError?, !StagedUpdate.isExpected(error) { return move(to: .failed) }
        if case .available = phase { return }
        if case .failed = phase { return }
        move(to: .idle(lastChecked: lastChecked))
    }

    // MARK: What a person can do

    /// The declaration's status state for the phase, and the value its words show.
    var stateID: String {
        switch phase {
        case .idle(nil): "never"
        case .idle: "checked"
        case .checking: "checking"
        case .available: "available"
        case .downloading: "downloading"
        case .ready: "ready"
        case .failed: "failed"
        }
    }

    var value: String? {
        if case let .idle(date?) = phase {
            return date.formatted(Date.FormatStyle(date: Calendar.current.isDateInToday(date) ? .omitted : .abbreviated, time: .shortened)
                .locale(PickerWords.locale))
        }
        return phase.version
    }

    var fraction: Double? {
        if case let .downloading(_, fraction) = phase { fraction } else { nil }
    }

    func canPerform(_ action: SettingsAction) -> Bool {
        if action == .checkForUpdates, updatingPolicy { return false }
        return switch (action, phase) {
        case (.checkForUpdates, .idle), (.checkForUpdates, .failed), (.installUpdate, .available): true
        case (.restartToUpdate, .ready): canRestart()
        default: false
        }
    }

    func perform(_ action: SettingsAction) {
        guard canPerform(action) else { return }
        switch action {
        case .checkForUpdates: if check() { move(to: .checking) }
        case .installUpdate:
            if case let .available(version) = phase { move(to: .downloading(version: version, fraction: nil)) }
            install()
        case .restartToUpdate: _ = restart()
        default: break
        }
    }

    /// The updater's item in the Ibis menu and the menu bar menu.
    var menuEntry: MenuEntry {
        switch phase {
        case .idle, .failed: entry(PickerWords.text(.checkForUpdates), .checkForUpdates)
        case .checking: entry(SettingsDeclaration.text("settings-updates-checking"), nil)
        case .available: entry(SettingsDeclaration.text("settings-updates-install"), .installUpdate)
        case let .downloading(version, _): entry(SettingsDeclaration.text("settings-updates-downloading", version), nil)
        case .ready: entry(PickerWords.text(.noticeRestartAction), .restartToUpdate)
        }
    }

    private func entry(_ title: String, _ action: SettingsAction?) -> MenuEntry {
        MenuEntry(title: title, isEnabled: action.map(canPerform) ?? false, action: action)
    }

    /// The menu item's own action, refused if the phase has moved on since the menu showed it.
    func performMenuEntry(_ action: SettingsAction? = nil) {
        guard let action = action ?? menuEntry.action else { return }
        perform(action)
    }

    /// Restart in the picker's notice: the update applies as soon as no citation is in progress.
    func restartWhenFree() -> Bool { isReady && restart() }

    var isReady: Bool {
        if case .ready = phase { true } else { false }
    }

    private func move(to next: Phase) {
        guard next != phase else { return }
        phase = next
        changed()
    }
}

private extension UpdateStatus.Phase {
    var version: String? {
        switch self {
        case let .available(version), let .downloading(version, _), let .ready(version): version
        case .idle, .checking, .failed: nil
        }
    }
}
