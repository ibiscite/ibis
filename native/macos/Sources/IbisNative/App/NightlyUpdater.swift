#if canImport(Sparkle)
import AppKit
import Sparkle
import UserNotifications

/// Sparkle owns verification and replacement. The app decides when replacing
/// the running process interrupts nobody (`StagedUpdate`).
@MainActor
final class NightlyUpdater: NSObject, SPUUpdaterDelegate, SPUUserDriver, UNUserNotificationCenterDelegate {
    private let bundle: Bundle
    private let feed: String
    private let staged: StagedUpdate
    private lazy var updater = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: self, delegate: self)
    private var engine: EngineClient?
    private var policy: UpdatesResult?
    private var started = false
    private var checkingManually = false
    private var openSettings: () -> Void = {}
    private static let notificationID = "ibis.update"
    /// What the updater is doing, for Settings, the menus and the picker's notice.
    private(set) lazy var status = UpdateStatus(
        phase: .idle(lastChecked: updater.lastUpdateCheckDate), automatic: false,
        check: { [weak self] in self?.checkNow() ?? false },
        install: { [weak self] in self?.installFound() },
        restart: { [weak self] in self?.restartNow() ?? false },
        canRestart: { [weak self] in self.map { !$0.staged.restarting && $0.staged.canRestart } ?? false },
        setAutomatic: { [weak self] in self?.setAutomatic($0) },
        channel: FeedChannel.built(feed), setChannel: { [weak self] in self?.setChannel($0) })
    /// Sparkle's question about an update found while updates are not automatic, until Install answers it.
    private var foundReply: ((SPUUserUpdateChoice) -> Void)?
    /// The person chose Install and Relaunch: the update applies once ready, without waiting for idle.
    private var installRequested = false
    private var foundVersion: String?
    private var expectedLength: UInt64 = 0
    private var receivedLength: UInt64 = 0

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

    func start(engine: EngineClient, openSettings: @escaping () -> Void) {
        self.engine = engine
        self.openSettings = openSettings
        UNUserNotificationCenter.current().delegate = self
        loadPolicy(.read)
    }

    private func loadPolicy(_ request: UpdatesRequest, checkAfter: Bool = false) {
        guard let engine, !status.updatingPolicy else { return }
        status.updatingPolicy = true
        Task {
            defer {
                status.updatingPolicy = false
                status.changed()
            }
            do {
                let policy = try await engine.updates(request)
                applyPolicy(policy)
                status.reportPolicyFailure(false)
                try startIfNeeded()
                if checkAfter {
                    if !beginCheck(manual: true), !updater.sessionInProgress {
                        status.notFound(lastChecked: updater.lastUpdateCheckDate)
                    }
                } else {
                    if status.phase == .failed { status.notFound(lastChecked: updater.lastUpdateCheckDate) }
                    if case .setChannel = request, policy.checks { _ = beginCheck(manual: false) }
                }
            } catch {
                staged.failed(error)
                // A failed write may have committed before its reply was lost.
                // Reread once to reconcile and leave Check Now available for retry.
                if let stored = try? await engine.updates(.read) {
                    applyPolicy(stored)
                    do { try startIfNeeded() } catch { staged.failed(error) }
                } else {
                    updater.automaticallyChecksForUpdates = false
                    updater.automaticallyDownloadsUpdates = false
                    staged.quiet = false
                }
                status.reportPolicyFailure(true)
            }
        }
    }

    private func startIfNeeded() throws {
        guard !started else { return }
        if updater.sendsSystemProfile { updater.sendsSystemProfile = false }
        try updater.start()
        started = true
    }

    private func applyPolicy(_ policy: UpdatesResult) {
        let channelChanged = self.policy.map { $0.channel != policy.channel } ?? false
        self.policy = policy
        status.applyPolicy(policy)
        updater.updateCheckInterval = TimeInterval(policy.intervalSeconds)
        updater.automaticallyChecksForUpdates = policy.checks
        updater.automaticallyDownloadsUpdates = policy.checks
        staged.quiet = policy.checks
        if channelChanged, let reply = foundReply {
            foundReply = nil
            clearAlert()
            status.dismissed(lastChecked: updater.lastUpdateCheckDate)
            reply(.dismiss)
        }
        if policy.checks, foundReply != nil { answerFound(requested: false) }
    }

    private static func isHTTPS(_ url: URL?) -> Bool {
        url?.scheme == "https" && url?.host != nil && url?.user == nil && url?.password == nil
    }

    private func restartNow() -> Bool {
        if let event = NSApp.currentEvent, event.type == .keyDown, event.isARepeat { return false }
        return staged.request()
    }

    private func setAutomatic(_ automatic: Bool) {
        loadPolicy(.setChecks(on: automatic))
    }

    /// Manual checks use Sparkle's background driver for verification and staging.
    private func checkNow() -> Bool {
        guard !status.updatingPolicy, !updater.sessionInProgress, !staged.isStaged else { return false }
        loadPolicy(.read, checkAfter: true)
        return true
    }

    private func beginCheck(manual: Bool) -> Bool {
        guard updater.canCheckForUpdates, !updater.sessionInProgress, !staged.isStaged else { return false }
        checkingManually = manual
        updater.checkForUpdatesInBackground()
        return true
    }

    private func installFound() { answerFound(requested: true) }

    private func answerFound(requested: Bool) {
        guard let reply = foundReply else { return }
        foundReply = nil
        clearAlert()
        // Sparkle fetches or unpacks the update, then asks again in showReady, where it stages.
        installRequested = requested
        if !requested { status.found(version: foundVersion ?? "", downloading: true) }
        reply(.install)
    }

    private func stage(version: String?, requested: Bool = false, _ install: @escaping () -> Void) {
        staged.stage(install, requested: requested)
        status.ready(version: version ?? foundVersion ?? "")
        if !requested { alertForAction() }
    }

    private var channel: String { policy?.channel.rawValue ?? FeedChannel.built(feed) }

    private func setChannel(_ channel: String) {
        guard let channel = UpdateChannel(rawValue: channel) else { return }
        loadPolicy(.setChannel(channel: channel))
    }

    func feedURLString(for updater: SPUUpdater) -> String? { FeedChannel.feed(feed, for: channel) }

    private func alertForAction() {
        guard !checkingManually, !NSApp.isActive else { return }
        Task {
            let center = UNUserNotificationCenter.current()
            guard (try? await center.requestAuthorization(options: [.alert])) == true,
                  (foundReply != nil || staged.isStaged), !staged.restarting, !NSApp.isActive else { return }
            let content = UNMutableNotificationContent()
            content.title = PickerWords.text(.updateOfferTitle)
            content.body = staged.isStaged ? PickerWords.text(.noticeRestartAction)
                : PickerWords.text(.updateOfferBody)
            try? await center.add(UNNotificationRequest(identifier: Self.notificationID, content: content, trigger: nil))
        }
    }

    private func clearAlert() {
        let center = UNUserNotificationCenter.current()
        center.removePendingNotificationRequests(withIdentifiers: [Self.notificationID])
        center.removeDeliveredNotifications(withIdentifiers: [Self.notificationID])
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter,
                                            didReceive response: UNNotificationResponse) async {
        let identifier = response.notification.request.identifier
        let action = response.actionIdentifier
        await MainActor.run {
            guard identifier == Self.notificationID, action == UNNotificationDefaultActionIdentifier else { return }
            openSettings()
        }
    }

    func updaterWillRelaunchApplication(_ updater: SPUUpdater) {
        UpdateRelaunch.mark()
    }

    func updater(_ updater: SPUUpdater, mayPerform updateCheck: SPUUpdateCheck) throws {
        guard policy != nil, updateCheck == .updatesInBackground else { throw CocoaError(.userCancelled) }
    }

    func updater(_ updater: SPUUpdater, shouldProceedWithUpdate item: SUAppcastItem, updateCheck: SPUUpdateCheck) throws {
        guard !item.isInformationOnlyUpdate, item.installationType == "application", Self.isHTTPS(item.fileURL) else {
            throw CocoaError(.fileReadUnsupportedScheme)
        }
    }

    func updater(_ updater: SPUUpdater, didFindValidUpdate item: SUAppcastItem) {
        foundVersion = item.displayVersionString
        status.found(version: item.displayVersionString, downloading: updater.automaticallyDownloadsUpdates)
    }

    func updaterDidNotFindUpdate(_ updater: SPUUpdater) {
        status.notFound(lastChecked: updater.lastUpdateCheckDate ?? .now)
    }

    func updater(_ updater: SPUUpdater, willInstallUpdateOnQuit item: SUAppcastItem,
                 immediateInstallationBlock install: @escaping () -> Void) -> Bool {
        stage(version: item.displayVersionString, install)
        return true
    }

    func updater(_ updater: SPUUpdater, shouldDownloadReleaseNotesForUpdate item: SUAppcastItem) -> Bool { false }

    func show(_ request: SPUUpdatePermissionRequest, reply: @escaping (SUUpdatePermissionResponse) -> Void) {
        reply(SUUpdatePermissionResponse(automaticUpdateChecks: false, sendSystemProfile: false))
    }

    func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) { cancellation() }

    /// No window: a found update waits in Settings and the menus for Install, and one
    /// Sparkle already fetched is staged like an automatic one.
    func showUpdateFound(with item: SUAppcastItem, state: SPUUserUpdateState, reply: @escaping (SPUUserUpdateChoice) -> Void) {
        foundVersion = item.displayVersionString
        switch state.stage {
        case .notDownloaded, .downloaded, .installing:
            foundReply = reply
            // With automatic updates on, a found update goes ahead by itself and installs when Ibis is idle.
            if updater.automaticallyDownloadsUpdates { answerFound(requested: false) }
            else {
                status.found(version: item.displayVersionString, downloading: false)
                alertForAction()
            }
        @unknown default:
            reply(.dismiss)
        }
    }

    func showDownloadInitiated(cancellation: @escaping () -> Void) {
        expectedLength = 0
        receivedLength = 0
        status.progress(nil)
    }

    func showDownloadDidReceiveExpectedContentLength(_ expectedContentLength: UInt64) {
        expectedLength = expectedContentLength
    }

    func showDownloadDidReceiveData(ofLength length: UInt64) {
        receivedLength += length
        guard expectedLength > 0 else { return }
        status.progress(Double(receivedLength) / Double(expectedLength))
    }

    func showDownloadDidStartExtractingUpdate() { status.progress(nil) }
    func showExtractionReceivedProgress(_ progress: Double) {}
    func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) {
        stage(version: nil, requested: installRequested) { reply(.install) }
        installRequested = false
    }
    func showInstallingUpdate(withApplicationTerminated applicationTerminated: Bool,
                              retryTerminatingApplication: @escaping () -> Void) {}
    func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) { acknowledgement() }
    func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {}
    func showUpdateReleaseNotesFailedToDownloadWithError(_ error: any Error) {}
    func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) { acknowledgement() }
    func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        staged.failed(error)
        status.failed(error)
        acknowledgement()
    }

    func dismissUpdateInstallation() {
        clearAlert()
        foundReply = nil
        status.dismissed(lastChecked: updater.lastUpdateCheckDate)
    }

    func updater(_ updater: SPUUpdater, didAbortWithError error: any Error) {
        installRequested = false
        staged.failed(error)
        status.failed(error)
    }

    func updater(_ updater: SPUUpdater, didFinishUpdateCycleFor updateCheck: SPUUpdateCheck, error: (any Error)?) {
        if !staged.isStaged && foundReply == nil { clearAlert() }
        installRequested = false
        checkingManually = false
        staged.finished(error: error)
        status.cycleEnded(lastChecked: updater.lastUpdateCheckDate, error: error, staged: staged.isStaged)
    }
}
#endif
