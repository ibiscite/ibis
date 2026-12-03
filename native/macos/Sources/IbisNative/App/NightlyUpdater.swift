#if canImport(Sparkle)
import AppKit
import Sparkle

/// Sparkle owns verification and replacement. The app decides when replacing
/// the running process interrupts nobody (`StagedUpdate`).
@MainActor
final class NightlyUpdater: NSObject, SPUUpdaterDelegate, SPUUserDriver {
    private let bundle: Bundle
    private let feed: String
    private let staged: StagedUpdate
    private lazy var updater = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: self, delegate: self)
    private lazy var command: NSMenuItem = {
        let item = NSMenuItem(title: PickerWords.text(.noticeRestartAction), action: #selector(restart), keyEquivalent: "")
        item.target = self
        return item
    }()

    private init(bundle: Bundle, feed: String, staged: StagedUpdate) {
        self.bundle = bundle
        self.feed = feed
        self.staged = staged
    }

    static func make(bundle: Bundle = .main, staged: StagedUpdate) -> NightlyUpdater? {
        let framework = Bundle(for: SPUUpdater.self)
        guard framework.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String == "2.10.1",
              bundle.bundleIdentifier == "com.ibiscite.ibis.native",
              let feed = bundle.object(forInfoDictionaryKey: "SUFeedURL") as? String,
              isHTTPS(URL(string: feed)),
              let encodedKey = bundle.object(forInfoDictionaryKey: "SUPublicEDKey") as? String,
              Data(base64Encoded: encodedKey)?.count == 32,
              bundle.object(forInfoDictionaryKey: "SURequireSignedFeed") as? Bool == true,
              bundle.object(forInfoDictionaryKey: "SUVerifyUpdateBeforeExtraction") as? Bool == true,
              bundle.object(forInfoDictionaryKey: "SUSignedFeedFailureExpirationInterval") as? Int == 0,
              bundle.object(forInfoDictionaryKey: "SUEnableAutomaticChecks") as? Bool == true,
              bundle.object(forInfoDictionaryKey: "SUAllowsAutomaticUpdates") as? Bool == true,
              bundle.object(forInfoDictionaryKey: "SUAutomaticallyUpdate") as? Bool == true,
              bundle.object(forInfoDictionaryKey: "SUShowReleaseNotes") as? Bool == false else { return nil }
        return NightlyUpdater(bundle: bundle, feed: feed, staged: staged)
    }

    var restarting: Bool { staged.restarting }
    var isStaged: Bool { staged.isStaged }

    var restartItem: NSMenuItem? {
        guard staged.isStaged, !staged.restarting else { return nil }
        command.isEnabled = staged.canRestart
        return command
    }

    var canTerminate: Bool {
        // Sparkle can replace the bundle on ordinary Quit before it delivers
        // the staged callback. Guard the entire update session.
        staged.restarting || (!staged.isStaged && !updater.sessionInProgress) || staged.canRestart
    }

    var releaseNotes: NSAttributedString? {
        guard let lines = bundle.object(forInfoDictionaryKey: "IbisReleaseNotes") as? [String],
              lines.count == 2, lines.allSatisfy({ !$0.isEmpty && $0.rangeOfCharacter(from: .newlines) == nil }) else { return nil }
        return NSAttributedString(string: lines.joined(separator: "\n"))
    }

    func start() {
        if updater.sendsSystemProfile { updater.sendsSystemProfile = false }
        try? updater.start()
    }

    private static func isHTTPS(_ url: URL?) -> Bool {
        url?.scheme == "https" && url?.host != nil && url?.user == nil && url?.password == nil
    }

    @objc private func restart() {
        if let event = NSApp.currentEvent, event.type == .keyDown, event.isARepeat { return }
        staged.restartNow()
    }

    func feedURLString(for updater: SPUUpdater) -> String? { feed }

    func updaterWillRelaunchApplication(_ updater: SPUUpdater) {
        UpdateRelaunch.mark()
    }

    func updater(_ updater: SPUUpdater, mayPerform updateCheck: SPUUpdateCheck) throws {
        guard updateCheck == .updatesInBackground else { throw CocoaError(.userCancelled) }
    }

    func updater(_ updater: SPUUpdater, shouldProceedWithUpdate item: SUAppcastItem, updateCheck: SPUUpdateCheck) throws {
        guard !item.isInformationOnlyUpdate, item.installationType == "application", Self.isHTTPS(item.fileURL) else {
            throw CocoaError(.fileReadUnsupportedScheme)
        }
    }

    func updater(_ updater: SPUUpdater, willInstallUpdateOnQuit item: SUAppcastItem,
                 immediateInstallationBlock install: @escaping () -> Void) -> Bool {
        staged.stage(install)
        return true
    }

    func updater(_ updater: SPUUpdater, shouldDownloadReleaseNotesForUpdate item: SUAppcastItem) -> Bool { false }

    func show(_ request: SPUUpdatePermissionRequest, reply: @escaping (SUUpdatePermissionResponse) -> Void) {
        reply(SUUpdatePermissionResponse(automaticUpdateChecks: false, sendSystemProfile: false))
    }

    func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) { cancellation() }

    func showUpdateFound(with item: SUAppcastItem, state: SPUUserUpdateState, reply: @escaping (SPUUserUpdateChoice) -> Void) {
        reply(.skip)
    }

    func showDownloadInitiated(cancellation: @escaping () -> Void) {}
    func showDownloadDidReceiveExpectedContentLength(_ expectedContentLength: UInt64) {}
    func showDownloadDidReceiveData(ofLength length: UInt64) {}
    func showDownloadDidStartExtractingUpdate() {}
    func showExtractionReceivedProgress(_ progress: Double) {}
    func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) { reply(.skip) }
    func showInstallingUpdate(withApplicationTerminated applicationTerminated: Bool,
                              retryTerminatingApplication: @escaping () -> Void) {}
    func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) { acknowledgement() }
    func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {}
    func showUpdateReleaseNotesFailedToDownloadWithError(_ error: any Error) {}
    func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) { acknowledgement() }
    func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        staged.failed(error)
        acknowledgement()
    }

    func dismissUpdateInstallation() {}

    func updater(_ updater: SPUUpdater, didAbortWithError error: any Error) {
        staged.failed(error)
    }

    func updater(_ updater: SPUUpdater, didFinishUpdateCycleFor updateCheck: SPUUpdateCheck, error: (any Error)?) {
        staged.finished(error: error)
    }
}
#endif
