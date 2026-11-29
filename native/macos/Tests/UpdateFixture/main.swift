import AppKit
import CryptoKit
import Sparkle

// sign_update accepts a base64 Ed25519 seed on stdin. Keep fixture keys
// out of the login keychain and off disk.
if CommandLine.arguments.dropFirst().first == "--generate-key" {
    let key = Curve25519.Signing.PrivateKey()
    print(key.publicKey.rawRepresentation.base64EncodedString())
    print(key.rawRepresentation.base64EncodedString())
    exit(0)
}

@MainActor
final class DraftEditor: NSTextView {
    private(set) var returnEvents: [(marked: Bool, repeated: Bool)] = []

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 36 {
            returnEvents.append((hasMarkedText(), event.isARepeat))
        }
        super.keyDown(with: event)
    }
}

@MainActor
final class UpdateFixture: NSObject, NSApplicationDelegate, SPUUpdaterDelegate, SPUUserDriver {
    private let bundle = Bundle.main
    private let directory = Bundle.main.bundleURL.deletingLastPathComponent()
    private lazy var updater = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: self, delegate: self)
    private var restart: (() -> Void)?
    private var activeDraft = true

    private var unguardedQuit: Bool { bundle.object(forInfoDictionaryKey: "FixtureUnguardedQuit") as? Bool == true }

    func applicationDidFinishLaunching(_ notification: Notification) {
        let version = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as! String
        record("launch \(version)")
        guard version == "1" else {
            NSApp.terminate(nil)
            return
        }
        do {
            try updater.start()
            precondition(updater.automaticallyDownloadsUpdates)
            updater.checkForUpdatesInBackground()
        } catch {
            fail(error)
        }
    }

    func updater(_ updater: SPUUpdater, willInstallUpdateOnQuit item: SUAppcastItem,
                 immediateInstallationBlock install: @escaping () -> Void) -> Bool {
        restart = install
        record("verified and staged \(item.versionString)")
        let command = NSMenuItem(title: "Restart to Update", action: #selector(requestRestart), keyEquivalent: "")
        command.target = self

        if !unguardedQuit { exerciseInput() }
        precondition(NSApp.sendAction(command.action!, to: command.target, from: command))
        precondition(restart != nil)
        if !unguardedQuit { NSApp.terminate(nil) }

        Task {
            for _ in 0..<400 {
                if FileManager.default.fileExists(atPath: directory.appendingPathComponent("continue").path) {
                    if unguardedQuit {
                        record("ordinary quit while draft active")
                        NSApp.terminate(nil)
                    } else {
                        activeDraft = false
                        precondition(NSApp.sendAction(command.action!, to: command.target, from: command))
                    }
                    return
                }
                do { try await Task.sleep(for: .milliseconds(50)) } catch { return }
            }
            preconditionFailure("No continuation received")
        }
        return true
    }

    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard !unguardedQuit, activeDraft, restart != nil else { return .terminateNow }
        record("termination refused while draft active")
        return .terminateCancel
    }

    private func exerciseInput() {
        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 140),
                              styleMask: [.titled], backing: .buffered, defer: false)
        let editor = DraftEditor(frame: NSRect(x: 20, y: 60, width: 360, height: 60))
        editor.string = "Invented citation in progress"
        window.contentView?.addSubview(editor)
        precondition(window.makeFirstResponder(editor))

        func pressReturn(repeated: Bool) {
            precondition(window.firstResponder === editor)
            let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                         windowNumber: window.windowNumber, context: nil, characters: "\r",
                                         charactersIgnoringModifiers: "\r", isARepeat: repeated, keyCode: 36)!
            window.sendEvent(event)
            precondition(restart != nil, "Return accepted the update")
        }

        editor.insertText(" with a page", replacementRange: NSRange(location: editor.string.utf16.count, length: 0))
        pressReturn(repeated: false)
        editor.setMarkedText("文", selectedRange: NSRange(location: 1, length: 0),
                             replacementRange: NSRange(location: NSNotFound, length: 0))
        precondition(editor.hasMarkedText())
        pressReturn(repeated: false)
        editor.unmarkText()
        pressReturn(repeated: true)
        let events = editor.returnEvents
        precondition(events.count == 3 && !events[0].marked && events[1].marked && events[2].repeated)
        precondition(editor.string.hasPrefix("Invented citation in progress with a page"))
        record("Return, marked text, and repeated Return left restart pending")
    }

    @objc private func requestRestart() {
        guard !activeDraft else {
            record("restart action refused while draft active")
            return
        }
        guard let install = restart else { return }
        restart = nil
        record("explicit restart")
        install()
    }

    func updater(_ updater: SPUUpdater, didFinishUpdateCycleFor updateCheck: SPUUpdateCheck, error: (any Error)?) {
        if let error { fail(error) }
    }

    func showUpdateFound(with item: SUAppcastItem, state: SPUUserUpdateState,
                         reply: @escaping (SPUUserUpdateChoice) -> Void) {
        record("unexpected update offer")
        reply(.skip)
        NSApp.terminate(nil)
    }

    func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        acknowledgement()
        fail(error)
    }

    func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        acknowledgement()
        fail(error)
    }

    func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) { reply(.skip) }

    func show(_ request: SPUUpdatePermissionRequest,
              reply: @escaping (SUUpdatePermissionResponse) -> Void) {
        reply(SUUpdatePermissionResponse(automaticUpdateChecks: false, sendSystemProfile: false))
    }
    func showUserInitiatedUpdateCheck(cancellation: @escaping () -> Void) {}
    func showUpdateReleaseNotes(with downloadData: SPUDownloadData) {}
    func showUpdateReleaseNotesFailedToDownloadWithError(_ error: any Error) {}
    func showDownloadInitiated(cancellation: @escaping () -> Void) {}
    func showDownloadDidReceiveExpectedContentLength(_ expectedContentLength: UInt64) {}
    func showDownloadDidReceiveData(ofLength length: UInt64) {}
    func showDownloadDidStartExtractingUpdate() {}
    func showExtractionReceivedProgress(_ progress: Double) {}
    func showInstallingUpdate(withApplicationTerminated applicationTerminated: Bool,
                              retryTerminatingApplication: @escaping () -> Void) {}
    func showUpdateInstalledAndRelaunched(_ relaunched: Bool, acknowledgement: @escaping () -> Void) {
        acknowledgement()
    }
    func dismissUpdateInstallation() {}

    private func fail(_ error: any Error) {
        var cause: NSError? = error as NSError
        var codes: [String] = []
        while let current = cause {
            codes.append("\(current.domain):\(current.code)")
            cause = current.userInfo[NSUnderlyingErrorKey] as? NSError
        }
        record("error \(codes.joined(separator: " "))")
        NSApp.terminate(nil)
    }

    private func record(_ line: String) {
        let file = try! FileHandle(forWritingTo: directory.appendingPathComponent("events"))
        defer { try! file.close() }
        try! file.seekToEnd()
        try! file.write(contentsOf: Data((line + "\n").utf8))
    }
}

MainActor.assumeIsolated {
    let app = NSApplication.shared
    let fixture = UpdateFixture()
    app.delegate = fixture
    app.setActivationPolicy(.accessory)
    withExtendedLifetime(fixture) { app.run() }
}
