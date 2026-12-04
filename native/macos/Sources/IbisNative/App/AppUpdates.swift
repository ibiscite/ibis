import AppKit

@MainActor
final class AppUpdates {
    private let picker: () -> (PickerPanel, PickerStore)?
    private let isIdle: () -> Bool

    /// `isIdle` says nobody is working in Ibis outside the picker: no Settings,
    /// Library or About window, shortcut recording or the paste permission alert or guide.
    init(picker: @escaping () -> (PickerPanel, PickerStore)?, isIdle: @escaping () -> Bool) {
        self.picker = picker
        self.isIdle = isIdle
    }

    #if canImport(Sparkle)
    private lazy var updater = NightlyUpdater.make(staged: StagedUpdate(canRestart: { [weak self] in
        guard let (panel, store) = self?.picker() else { return false }
        return !panel.pickerIsOpen && store.canRestartForUpdate
    }, isIdle: { [weak self] in self?.isIdle() == true }))

    var restarting: Bool { updater?.restarting == true }
    var canTerminate: Bool { updater?.canTerminate != false }
    var restartItem: NSMenuItem? { updater?.restartItem }
    var releaseNotes: NSAttributedString? { updater?.releaseNotes }
    /// The updater's state for Copy Diagnostics.
    var diagnostics: UpdateFacts? {
        guard let updater else { return nil }
        return .current(staged: updater.isStaged)
    }

    func start() { updater?.start() }
    #else
    var restarting: Bool { false }
    var canTerminate: Bool { true }
    var restartItem: NSMenuItem? { nil }
    var releaseNotes: NSAttributedString? { nil }
    var diagnostics: UpdateFacts? { nil }

    func start() {}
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
    private let defaults: PreferenceStore
    private let interval: TimeInterval
    private var install: (() -> Void)?
    private var timer: Timer?
    private(set) var restarting = false

    /// `canRestart` says no citation is in progress; `isIdle` adds that nobody
    /// is working in Ibis at all.
    init(canRestart: @escaping () -> Bool, isIdle: @escaping () -> Bool,
         defaults: PreferenceStore = UserDefaults.standard, interval: TimeInterval = 60) {
        restartAllowed = canRestart
        self.isIdle = isIdle
        self.defaults = defaults
        self.interval = interval
    }

    var isStaged: Bool { install != nil }
    var canRestart: Bool { restartAllowed() }

    /// Sparkle staged an update. Look for an idle moment after Sparkle's
    /// callback returns, then on a coarse timer while the update waits. Both run
    /// only in the run loop's default mode, so neither fires while a menu is open.
    func stage(_ install: @escaping () -> Void) {
        self.install = install
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: interval, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { _ = self?.installIfIdle() }
        }
        RunLoop.main.perform(inModes: [.default]) { [weak self] in
            MainActor.assumeIsolated { _ = self?.installIfIdle() }
        }
    }

    /// Restart to Update: the person chose now, so only a citation in progress holds it.
    @discardableResult
    func restartNow() -> Bool { apply(when: canRestart) }

    @discardableResult
    func installIfIdle() -> Bool { apply(when: canRestart && isIdle()) }

    private func apply(when ready: Bool) -> Bool {
        guard ready, let install, !restarting else { return false }
        restarting = true
        stopTimer()
        install()
        return true
    }

    /// Sparkle ended the update cycle: nothing is staged any more.
    func finished(error: (any Error)?, now: Date = .now) {
        failed(error, now: now)
        install = nil
        restarting = false
        stopTimer()
    }

    func failed(_ error: (any Error)?, now: Date = .now) {
        guard let error = error as NSError?, !Self.isExpected(error) else { return }
        defaults.set(["domain": error.domain, "code": error.code, "date": now], forKey: Self.failureKey)
    }

    static func lastFailure(defaults: PreferenceStore = UserDefaults.standard) -> Failure? {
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
    private static func isExpected(_ error: NSError) -> Bool {
        (error.domain == NSCocoaErrorDomain && error.code == NSUserCancelledError)
            || (error.domain == "SUSparkleErrorDomain" && [1001, 4007].contains(error.code))
    }
}
