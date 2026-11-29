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
final class UpdateFixture: NSObject, NSApplicationDelegate, SPUUserDriver {
    private let bundle = Bundle.main
    private let result = Bundle.main.bundleURL.deletingLastPathComponent().appendingPathComponent("events")
    private lazy var updater = SPUUpdater(hostBundle: bundle, applicationBundle: bundle, userDriver: self, delegate: nil)
    private var offerReply: ((SPUUserUpdateChoice) -> Void)?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let version = bundle.object(forInfoDictionaryKey: "CFBundleVersion") as! String
        record("launch \(version)")
        guard version == "1" else {
            NSApp.terminate(nil)
            return
        }
        do {
            try updater.start()
            updater.checkForUpdates()
        } catch {
            fail(error)
        }
    }

    func showUpdateFound(with appcastItem: SUAppcastItem, state: SPUUserUpdateState,
                         reply: @escaping (SPUUserUpdateChoice) -> Void) {
        record("offer \(appcastItem.versionString)")
        offerReply = reply

        let window = NSWindow(contentRect: NSRect(x: 0, y: 0, width: 400, height: 140),
                              styleMask: [.titled], backing: .buffered, defer: false)
        let editor = DraftEditor(frame: NSRect(x: 20, y: 60, width: 360, height: 60))
        editor.string = "Invented citation in progress"
        let install = NSButton(title: "Install", target: self, action: #selector(installUpdate))
        install.frame = NSRect(x: 290, y: 14, width: 90, height: 32)
        install.keyEquivalent = ""
        window.contentView?.addSubview(editor)
        window.contentView?.addSubview(install)
        window.defaultButtonCell = nil
        precondition(window.makeFirstResponder(editor))

        func pressReturn(repeated: Bool) {
            precondition(window.firstResponder === editor)
            let event = NSEvent.keyEvent(with: .keyDown, location: .zero, modifierFlags: [], timestamp: 0,
                                         windowNumber: window.windowNumber, context: nil, characters: "\r",
                                         charactersIgnoringModifiers: "\r", isARepeat: repeated, keyCode: 36)!
            window.sendEvent(event)
            precondition(offerReply != nil, "Return accepted the update")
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
        record("Return, marked text, and repeated Return left the offer pending")
        install.performClick(nil)
        precondition(offerReply == nil)
    }

    @objc private func installUpdate() {
        guard let reply = offerReply else { return }
        offerReply = nil
        record("explicit install")
        reply(.install)
    }

    func showUpdateNotFoundWithError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        record("no-update \((error as NSError).code)")
        acknowledgement()
        NSApp.terminate(nil)
    }

    func showUpdaterError(_ error: any Error, acknowledgement: @escaping () -> Void) {
        acknowledgement()
        fail(error)
    }

    func showReady(toInstallAndRelaunch reply: @escaping (SPUUserUpdateChoice) -> Void) {
        record("ready to relaunch")
        reply(.install)
    }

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
    func dismissUpdateInstallation() { offerReply = nil }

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
        let file = try! FileHandle(forWritingTo: result)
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
