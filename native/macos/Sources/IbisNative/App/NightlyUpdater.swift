#if canImport(Sparkle)
import AppKit
import Sparkle

/// Sparkle owns verification and replacement. The app decides when replacing
/// the running process interrupts nobody (`StagedUpdate`).
@MainActor
final class NightlyUpdater: NSObject, SPUUpdaterDelegate, SPUUserDriver {
    private let bundle: Bundle
    private let feed: String
    private var engine: EngineClient?
    private var applying = false
    private let staged: StagedUpdate
    private lazy var updater = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: self, delegate: self)
    /// What the updater is doing, for Settings, the menus and the picker's notice.
    private(set) lazy var status = UpdateStatus(
        phase: .idle(lastChecked: updater.lastUpdateCheckDate), automatic: updater.automaticallyDownloadsUpdates,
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

    func start(engine: EngineClient) async {
        self.engine = engine
        guard await configure(.read) else { return }
        if updater.sendsSystemProfile { updater.sendsSystemProfile = false }
        try? updater.start()
    }

    private func configure(_ request: UpdatesRequest) async -> Bool {
        guard let engine, let policy = try? await engine.updates(request), policy.available else { return false }
        applying = true
        defer { applying = false }
        status.automatic = policy.checks
        status.channel = policy.channel.rawValue
        updater.updateCheckInterval = TimeInterval(policy.intervalSeconds)
        updater.automaticallyChecksForUpdates = policy.checks
        updater.automaticallyDownloadsUpdates = policy.checks
        staged.quiet = policy.checks
        return true
    }

    private static func isHTTPS(_ url: URL?) -> Bool {
        url?.scheme == "https" && url?.host != nil && url?.user == nil && url?.password == nil
    }

    private func restartNow() -> Bool {
        if let event = NSApp.currentEvent, event.type == .keyDown, event.isARepeat { return false }
        return staged.request()
    }

    /// Turning automatic updates on answers a waiting offer: Sparkle fetches it, and it installs when Ibis is idle.
    private func setAutomatic(_ automatic: Bool) {
        guard !applying else { return }
        Task {
            if await configure(.setChecks(on: automatic)), automatic, foundReply != nil {
                answerFound(requested: false)
            }
        }
    }

    /// Check Now runs the same background check Sparkle schedules, so every check
    /// passes the same verification and staging.
    private func checkNow() -> Bool {
        guard updater.canCheckForUpdates, !updater.sessionInProgress, !staged.isStaged else { return false }
        updater.checkForUpdatesInBackground()
        return true
    }

    private func installFound() { answerFound(requested: true) }

    private func answerFound(requested: Bool) {
        guard let reply = foundReply else { return }
        foundReply = nil
        // Sparkle fetches or unpacks the update, then asks again in showReady, where it stages.
        installRequested = requested
        if !requested { status.found(version: foundVersion ?? "", downloading: true) }
        reply(.install)
    }

    private func stage(version: String?, requested: Bool = false, _ install: @escaping () -> Void) {
        staged.stage(install, requested: requested)
        status.ready(version: version ?? foundVersion ?? "")
    }

    private func setChannel(_ channel: String) {
        guard !applying, let choice = UpdateChannel(rawValue: channel) else { return }
        Task {
            if await configure(.setChannel(channel: choice)), status.automatic { _ = checkNow() }
        }
    }

    func feedURLString(for updater: SPUUpdater) -> String? { FeedChannel.feed(feed, for: status.channel) }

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
            else { status.found(version: item.displayVersionString, downloading: false) }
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
        foundReply = nil
        status.dismissed(lastChecked: updater.lastUpdateCheckDate)
    }

    func updater(_ updater: SPUUpdater, didAbortWithError error: any Error) {
        installRequested = false
        staged.failed(error)
        status.failed(error)
    }

    func updater(_ updater: SPUUpdater, didFinishUpdateCycleFor updateCheck: SPUUpdateCheck, error: (any Error)?) {
        installRequested = false
        staged.finished(error: error)
        status.cycleEnded(lastChecked: updater.lastUpdateCheckDate, error: error, staged: staged.isStaged)
    }
}
#endif
