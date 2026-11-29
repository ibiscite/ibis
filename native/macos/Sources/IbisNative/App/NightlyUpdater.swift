#if canImport(Sparkle)
import AppKit
import Sparkle

/// Sparkle owns verification and replacement. Its consent stays in Ibis's
/// status menu, which never takes the picker or the editor's keyboard focus.
@MainActor
final class NightlyUpdater: NSObject, SPUUpdaterDelegate, SPUUserDriver, NSMenuItemValidation {
    private enum Phase {
        case idle(String?)
        case checking
        case offered(String, (SPUUserUpdateChoice) -> Void)
        case installing
        case restarting
    }

    private let bundle: Bundle
    private let feed: String
    private let canInstall: () -> Bool
    private var phase = Phase.idle(nil)
    private var started = false
    private var confirming = false
    private var cancelDownload: (() -> Void)?
    private lazy var updater = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: self, delegate: self)
    private(set) lazy var command = NSMenuItem(title: "Check for Updates…", action: #selector(performCommand), keyEquivalent: "")

    var installing: Bool {
        switch phase {
        case .installing, .restarting: true
        default: false
        }
    }

    private init(bundle: Bundle, feed: String, canInstall: @escaping () -> Bool) {
        self.bundle = bundle
        self.feed = feed
        self.canInstall = canInstall
        super.init()
        command.target = self
    }

    static func make(bundle: Bundle = .main, canInstall: @escaping () -> Bool) -> NightlyUpdater? {
        let framework = Bundle(for: SPUUpdater.self)
        guard framework.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String == "2.10.1",
              bundle.bundleIdentifier == "com.ibiscite.ibis.native",
              let feed = bundle.object(forInfoDictionaryKey: "SUFeedURL") as? String,
              let url = URL(string: feed), url.scheme == "https", url.host != nil,
              let encodedKey = bundle.object(forInfoDictionaryKey: "SUPublicEDKey") as? String,
              Data(base64Encoded: encodedKey)?.count == 32,
              bundle.object(forInfoDictionaryKey: "SURequireSignedFeed") as? Bool == true,
              bundle.object(forInfoDictionaryKey: "SUVerifyUpdateBeforeExtraction") as? Bool == true,
              bundle.object(forInfoDictionaryKey: "SUSignedFeedFailureExpirationInterval") as? Int == 0,
              bundle.object(forInfoDictionaryKey: "SUEnableAutomaticChecks") as? Bool == false,
              bundle.object(forInfoDictionaryKey: "SUAllowsAutomaticUpdates") as? Bool == false,
              bundle.object(forInfoDictionaryKey: "SUShowReleaseNotes") as? Bool == false else { return nil }
        return NightlyUpdater(bundle: bundle, feed: feed, canInstall: canInstall)
    }

    func refreshCommand() {
        command.title = switch phase {
        case .idle(let status): status ?? "Check for Updates…"
        case .checking: "Checking for Updates…"
        case .offered(let version, _):
            canInstall() ? "Install Update \(version)…" : "Finish the Citation Before Updating"
        case .installing: cancelDownload == nil ? "Preparing Update…" : "Cancel Update"
        case .restarting: "Installing Update…"
        }
    }

    func validateMenuItem(_ menuItem: NSMenuItem) -> Bool {
        switch phase {
        case .idle: !started || updater.canCheckForUpdates
        case .offered: !confirming && canInstall()
        case .installing: cancelDownload != nil
        case .checking, .restarting: false
        }
    }

    @objc private func performCommand() {
        guard validateMenuItem(command) else { return }
        if let event = NSApp.currentEvent, event.type == .keyDown, event.isARepeat { return }
        switch phase {
        case .idle:
            do {
                if !started {
                    try updater.start()
                    started = true
                }
                updater.checkForUpdates()
            } catch {
                phase = .idle("Update Failed · Check Again…")
            }
        case .offered(let version, _):
            confirmInstall(version: version)
        case .installing:
            cancelDownload?()
        case .checking, .restarting:
            break
        }
    }

    private func confirmInstall(version: String) {
        confirming = true
        defer { confirming = false }
        NSApp.activate(ignoringOtherApps: true)
        guard Self.confirmation(version: version).runModal() == .alertSecondButtonReturn,
              case .offered(let offered, let reply) = phase, offered == version, canInstall() else { return }
        // Reserve the idle picker before Sparkle may stage an install on quit.
        phase = .installing
        reply(.install)
    }

    static func confirmation(version: String) -> NSAlert {
        let alert = NSAlert()
        alert.messageText = "Install Ibis Nightly \(version)?"
        alert.informativeText = "Ibis will restart to finish updating."
        let later = alert.addButton(withTitle: "Later")
        let install = alert.addButton(withTitle: "Install")
        later.keyEquivalent = "\r"
        install.keyEquivalent = ""
        return alert
    }

    func feedURLString(for updater: SPUUpdater) -> String? { feed }

    func updater(_ updater: SPUUpdater, mayPerform updateCheck: SPUUpdateCheck) throws {
        guard updateCheck == .updates else { throw CocoaError(.userCancelled) }
    }

    func updater(_ updater: SPUUpdater, shouldDownloadReleaseNotesForUpdate item: SUAppcastItem) -> Bool { false }

    func show(_ request: SPUUpdatePermissionRequest, reply: @escaping (SUUpdatePermissionResponse) -> Void) {
        reply(SUUpdatePermissionResponse(automaticUpdateChecks: false, sendSystemProfile: false))
    }

    func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) { phase = .checking }

    func showUpdateFound(with item: SUAppcastItem, state: SPUUserUpdateState, reply: @escaping (SPUUserUpdateChoice) -> Void) {
        guard state.userInitiated, state.stage != .installing, !item.isInformationOnlyUpdate,
              item.fileURL?.scheme == "https", item.installationType == "application" else {
            reply(.skip)
            return
        }
        phase = .offered(item.displayVersionString, reply)
    }

    func showDownloadInitiated(cancellation: @escaping () -> Void) { cancelDownload = cancellation }
    func showDownloadDidReceiveExpectedContentLength(_ expectedContentLength: UInt64) {}
    func showDownloadDidReceiveData(ofLength length: UInt64) {}
    func showDownloadDidStartExtractingUpdate() { cancelDownload = nil }
    func showExtractionReceivedProgress(_ progress: Double) {}

    func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) {
        guard installing, canInstall() else {
            reply(.skip)
            return
        }
        phase = .restarting
        reply(.install)
    }

    func showInstallingUpdate(withApplicationTerminated applicationTerminated: Bool,
                              retryTerminatingApplication: @escaping () -> Void) {}
    func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) { acknowledgement() }
    func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {}
    func showUpdateReleaseNotesFailedToDownloadWithError(_ error: any Error) {}

    func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        phase = .idle("Up to Date · Check Again…")
        acknowledgement()
    }

    func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        phase = .idle("Update Failed · Check Again…")
        acknowledgement()
    }

    func dismissUpdateInstallation() {
        cancelDownload = nil
        if case .idle = phase { return }
        phase = .idle(nil)
    }
}
#endif
