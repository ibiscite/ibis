import CIbisNative
import Foundation
import XCTest
@testable import IbisNative

final class PickerScreenTests: XCTestCase {
    @MainActor
    func testRenderedPeekFollowsTheSavedSwitchAndQuickRowToggles() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        _ = try await engine.setPreference(.previewPanel, .boolean(true))
        let store = PickerStore(engine: engine, file: fixture.library,
                                nativePasteDecision: { _, _, _ in IbisNoTarget })
        store.present(app: nil)
        defer { store.dismiss() }
        try await eventually { store.settled && store.libraryReady }
        store.type("invented")
        try await eventually { store.settled && store.rows.count == 2 && store.renderedPeek?.entry != nil }
        let other = try XCTUnwrap(store.rows.first { $0.id != store.peek }?.id)

        store.togglePeek(other)
        store.togglePeek(other)
        try await eventually { store.settled && store.highlight == other }
        XCTAssertNil(store.peek)
        XCTAssertNil(store.renderedPeek)

        store.togglePeek()
        try await eventually { store.peek == other && store.renderedPeek?.entry != nil }
        let saved = try await engine.readSettings()
        XCTAssertTrue(saved.preferences.previewPanel)
    }

    @MainActor
    func testNoMatchesDoesNotAdvertisePaste() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library,
                                nativePasteDecision: { _, _, _ in IbisPasted })
        store.present(app: fixture.opening.app, name: "Invented Writer", pid: 42)
        defer { store.dismiss() }

        try await eventually { store.settled && store.catalog != nil }
        store.type("lantern")
        try await eventually { store.settled && store.state?.screen.deliveryPlan.action == .paste }

        store.type("zzznevermatched")
        try await eventually { store.settled && store.state?.screen.empty?.kind == .noMatches }
        let screen = try XCTUnwrap(store.state?.screen)
        XCTAssertEqual(screen.deliveryPlan.action, .copy)
        XCTAssertEqual(screen.deliveryPlan.title, PickerWords.text(.copyCitation))
        let deliver = try XCTUnwrap(screen.actions.first { $0.id == .deliver })
        XCTAssertFalse(deliver.enabled)
        XCTAssertEqual(deliver.refusal?.cause, .noSelection)
    }

    /// Keyboard focus follows the screen model: a control holds focus only while it is drawn and can act.
    @MainActor
    func testFooterControlsHoldFocusOnlyWhileTheScreenOffersThem() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library,
                                nativePasteDecision: { _, _, _ in IbisPasted })
        store.performNoticeOffer = { _ in }
        store.present(app: fixture.opening.app, name: "Invented Writer", pid: 42)
        defer { store.dismiss() }
        func holding() -> Set<PickerControl> {
            let controls: [PickerControl] = [.format, .citation, .references, .delivery, .actions,
                                             .notice(.dismissNotice), .notice(.respondToNotice)]
            return Set(controls.filter { store.canHoldFocus($0, focused: $0) })
        }

        try await eventually { store.settled && store.libraryReady }
        store.type("lantern")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertEqual(holding(), [.format, .citation, .delivery, .actions])

        store.type("zzznevermatched")
        try await eventually { store.settled && !store.canRun(.deliver) }
        XCTAssertEqual(holding(), [.format, .actions], "No match leaves no citation to focus or deliver.")

        store.type("lantern")
        try await eventually { store.settled && store.canRun(.deliver) }
        store.add()
        store.type("bridges")
        try await eventually { store.settled && store.highlight != nil && store.added.count == 1 }
        store.add()
        try await eventually { store.settled && store.added.count == 2 }
        XCTAssertEqual(store.sections.first?.kind, .chosen)
        XCTAssertTrue(holding().isSuperset(of: [.citation, .delivery]))
        store.type("zzznevermatched")
        try await eventually { store.settled && store.screen?.empty?.kind == .noMatches }
        XCTAssertTrue(holding().contains(.references))

        store.offerNotices([.openAtLogin], completedDeliveries: 3)
        store.type("")
        try await eventually { store.settled && store.engineNotice?.prompt == .openAtLogin }
        let notice = try XCTUnwrap(store.engineNotice)
        XCTAssertTrue(holding().isSuperset(of: Set(store.noticeCommands.map(PickerControl.notice))))
        store.dismissNotice(notice)
        try await eventually { store.settled && store.engineNotice?.prompt != .openAtLogin }
        XCTAssertTrue(holding().isDisjoint(with: [.notice(.dismissNotice), .notice(.respondToNotice)]))
    }

    @MainActor
    func testUnreadableLibraryNamesTheFileAndOffersReplacement() async throws {
        let fixture = try Fixture()
        let unreadable = fixture.library.deletingLastPathComponent().appendingPathComponent("Unreadable.csljson")
        try Data("this is not CSL JSON".utf8).write(to: unreadable)
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: unreadable)
        store.present(app: nil, name: nil)
        defer { store.dismiss() }

        try await eventually { store.settled && store.state?.screen.empty?.kind == .unreadable }
        let empty = try XCTUnwrap(store.state?.screen.empty)
        XCTAssertNotNil(empty.detail)
        XCTAssertTrue(empty.title.contains("Unreadable.csljson"))
        XCTAssertEqual(empty.primary?.id, .chooseLibrary)
        XCTAssertNil(empty.secondary)
        XCTAssertFalse(store.showsFooter)
        XCTAssertNil(store.engineNotice)
        XCTAssertNil(store.screen?.searchPrompt)
        XCTAssertEqual(store.screen?.enterAction, .recovery)
    }
}
