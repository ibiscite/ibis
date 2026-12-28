import AppKit
import XCTest
@testable import IbisNative

final class ScreenTextTests: XCTestCase {
    @MainActor
    private func recognizedScreenshot(_ title: String) throws -> CGImage {
        let image = NSImage(size: NSSize(width: 1200, height: 160), flipped: false) { bounds in
            NSColor.white.setFill()
            NSBezierPath(rect: bounds).fill()
            (title as NSString).draw(at: NSPoint(x: 36, y: 48), withAttributes: [
                .font: NSFont.systemFont(ofSize: 48),
                .foregroundColor: NSColor.black,
            ])
            return true
        }
        let pixels = try XCTUnwrap(image.cgImage(forProposedRect: nil, context: nil, hints: nil))
        let lines: [String]
        do {
            lines = try ScreenText.recognize(pixels)
        } catch where "\(error)".contains("unknownError") {
            // Hosted Mac runners are virtual machines without the hardware Vision
            // recognition needs; a real Mac must still read the title.
            throw XCTSkip("Vision text recognition is unavailable on this machine")
        }
        XCTAssertEqual(lines, [title])
        return pixels
    }

    @MainActor
    func testPrintedPageSelectionStaysSeparateFromTheTranscription() {
        XCTAssertEqual(PagePhoto.words("12\nThe lanterns were blue."), "12")
        XCTAssertEqual(PagePhoto.words("12\nThe lanterns were blue.\n13"), "")
        XCTAssertEqual(PagePhoto.words("blue", page: ""), "")
        XCTAssertEqual(PagePhoto.words("", page: "13"), "")
        let prefix = PickerWords.text(.photoPrefix)
        XCTAssertEqual(PagePhoto.words("blüe", page: "13"), "“blüe” (\(prefix) 13)")
    }

    @MainActor
    func testMenuScreenSearchReplacesCommandsWithReferences() async throws {
        guard CGSessionCopyCurrentDictionary() != nil else { throw XCTSkip("A WindowServer session is needed.") }
        _ = NSApplication.shared
        let title = "Invented lanterns of North Quay"
        let image = try recognizedScreenshot(title)
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        let panel = PickerPanel(store: store, chooseLibrary: { _ in }, defaults: MemoryPreferences())
        panel.pinned = ("com.example.writer", "Writer", NSScreen.main)
        panel.summon()
        defer { panel.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.keepOpen = true
        XCTAssertTrue(store.run(.actions))
        try await eventually { store.settled && store.inPalette }

        store.canCaptureScreen = { true }
        store.captureScreen = { _ in image }
        let presenter = StatusItemMenu(snapshot: {
            .init(shortcut: nil, shortcutIssue: nil, secureInput: false, library: nil, paste: nil, pasteGranted: true)
        }, perform: { action in
            if action == .searchFromScreen { panel.searchFromScreen() }
        })
        presenter.menuWillOpen(presenter.menu)
        let item = try XCTUnwrap(presenter.menu.item(withTitle: PickerWords.text(.searchFromScreen)))
        presenter.menu.performActionForItem(at: presenter.menu.index(of: item))
        try await eventually(observed: store.clientProblem) { store.settled && !store.isSearchingScreen && !store.inPalette }
        XCTAssertEqual(store.rows.first?.title, title)
    }
}
