import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class PickerOpeningTests: XCTestCase {
    @MainActor
    func testFrontDocumentUsesTheEngineFormats() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.present(app: nil)
        defer { store.dismiss() }
        try await eventually { store.libraryReady }
        let formats = try XCTUnwrap(store.catalog?.documentExtensions)
        for name in ["Many words.QMD", "報告.typ", "<i>Title</i>.rmd", "<span class=\"nocase\">X</span>.md", "Paper.docx", "Paper.tex"] {
            XCTAssertTrue(formats.contains(URL(fileURLWithPath: name).pathExtension.lowercased()))
        }
        XCTAssertFalse(formats.contains("pdf"))
        try await eventually { store.documentCheckLabel != nil }
        store.openDocument = URL(fileURLWithPath: "/Invented/Lanterns.QMD")
        XCTAssertEqual(store.documentCheckLabel, PickerWords.text(.checkDocument, "Lanterns.QMD"))
        store.openDocument = URL(fileURLWithPath: "/Invented/Map.pdf")
        XCTAssertEqual(store.documentCheckLabel, PickerWords.text(.checkDocumentAction))
        store.openDocument = nil
        XCTAssertEqual(store.documentCheckLabel, PickerWords.text(.checkDocumentAction))
        store.type("lantern")
        XCTAssertNil(store.documentCheckLabel)
    }

    func testOpenApplicationEventShowsPicker() {
        XCTAssertFalse(PickerOpening.launchedAsLoginItem(launchEvent()))
        XCTAssertTrue(PickerOpening.launch(loginItem: false, pendingToggle: false).shouldShow)
    }

    /// Launched from a shell, AppKit's current event is a null descriptor, and
    /// asking it for an event class raises. Reading it must not.
    func testNullLaunchDescriptorIsReadWithoutRaising() {
        XCTAssertFalse(PickerOpening.launchedAsLoginItem(.null()))
        XCTAssertFalse(PickerOpening.launchedAsLoginItem(NSAppleEventDescriptor(string: "launch")))
    }

    func testLoginLaunchStaysQuiet() {
        let event = launchEvent()
        event.setParam(NSAppleEventDescriptor(enumCode: AEKeyword(keyAELaunchedAsLogInItem)),
                       forKeyword: AEKeyword(keyAEPropData))
        XCTAssertTrue(PickerOpening.launchedAsLoginItem(event))
        XCTAssertFalse(PickerOpening.launch(loginItem: true, pendingToggle: false).shouldShow)
    }

    func testQueuedToggleOwnsPickerOpening() {
        XCTAssertFalse(PickerOpening.launch(loginItem: false, pendingToggle: true).shouldShow)
    }

    func testUpdateRelaunchStaysQuietOnce() throws {
        let defaults = MemoryPreferences()
        let now = Date()
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now, granted: true)
        let afterUpdate = UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true) != nil
        XCTAssertTrue(afterUpdate)
        XCTAssertFalse(PickerOpening.launch(loginItem: false, pendingToggle: false, afterUpdate: afterUpdate).shouldShow)
        XCTAssertNil(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true))
    }

    func testUpdateRelaunchComparesTheAccessibilityGrant() throws {
        let defaults = MemoryPreferences()
        let now = Date()
        XCTAssertNil(UpdateRelaunch.lastGrantCheck(defaults: defaults))

        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now, granted: true)
        let kept = try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true))
        XCTAssertFalse(kept.lost)

        UpdateRelaunch.mark(defaults: defaults, build: "2", now: now, granted: true)
        let lost = try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "3", now: now, granted: false))
        XCTAssertTrue(lost.lost)
        XCTAssertEqual(UpdateRelaunch.lastGrantCheck(defaults: defaults),
                       .init(fromBuild: "2", toBuild: "3", before: true, after: false, date: now))

        // Never granted before the update is not a lost grant.
        UpdateRelaunch.mark(defaults: defaults, build: "3", now: now, granted: false)
        XCTAssertFalse(try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "4", now: now, granted: false)).lost)

        // A marker without the grant records it as unknown.
        defaults.set(["previousBuild": "4", "date": now], forKey: UpdateRelaunch.markerKey)
        let unknown = try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "5", now: now, granted: false))
        XCTAssertNil(unknown.before)
        XCTAssertFalse(unknown.lost)
        XCTAssertNil(UpdateRelaunch.lastGrantCheck(defaults: defaults)?.before)
    }

    func testAnOlderPerAppGrantIsComparedWithTheSameScopeAfterUpdating() throws {
        let defaults = MemoryPreferences()
        let now = Date()
        defaults.set(["previousBuild": "1", "date": now, "granted": true], forKey: UpdateRelaunch.markerKey)
        let check = try XCTUnwrap(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true))
        XCTAssertFalse(check.lost)
    }

    func testFailedOrExpiredUpdateDoesNotHidePicker() throws {
        let defaults = MemoryPreferences()
        let now = Date()
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now, granted: true)
        XCTAssertNil(UpdateRelaunch.consume(defaults: defaults, build: "1", now: now, granted: true))
        UpdateRelaunch.mark(defaults: defaults, build: "1", now: now, granted: true)
        XCTAssertNil(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now.addingTimeInterval(301), granted: true))
        XCTAssertNil(UpdateRelaunch.consume(defaults: defaults, build: "2", now: now, granted: true))
        XCTAssertNil(UpdateRelaunch.lastGrantCheck(defaults: defaults))
    }

    func testExplicitShowOverrulesUpdateRelaunch() {
        XCTAssertTrue(PickerOpening.launch(loginItem: false, pendingToggle: false,
                                           afterUpdate: true, showRequested: true).shouldShow)
    }

    private func launchEvent() -> NSAppleEventDescriptor {
        NSAppleEventDescriptor(eventClass: AEEventClass(kCoreEventClass), eventID: AEEventID(kAEOpenApplication),
                               targetDescriptor: nil, returnID: AEReturnID(kAutoGenerateReturnID),
                               transactionID: AETransactionID(kAnyTransactionID))
    }
}
