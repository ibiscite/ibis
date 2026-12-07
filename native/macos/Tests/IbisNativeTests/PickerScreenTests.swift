import CIbisNative
import Foundation
import XCTest
@testable import IbisNative

final class PickerScreenTests: XCTestCase {
    @MainActor
    func testReferenceListReopensAndCopiesThroughTheCheckedDelivery() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        var runs: [String?] = []
        var grants: [PickerDeliverResult] = []
        let store = PickerStore(engine: engine, file: fixture.library, openPicker: { request in
            runs.append(request.appRun)
            return try await engine.open(request)
        }, writeCitation: { grant in
            grants.append(grant)
            return 1
        }, nativePasteDecision: { _, _, _ in IbisCopyOnly })
        defer { store.dismiss() }

        func openWriter() async throws {
            store.present(app: "org.example.inventedwriter", name: "Invented Writer", pid: 42)
            try await eventually { store.settled && store.libraryReady }
            store.useFormatOnce("apa")
            try await eventually { store.settled && store.state?.format == "apa" }
        }
        try await openWriter()
        XCTAssertNil(store.action(.referenceList))
        for query in ["lanterns", "bridges"] {
            let before = grants.count
            store.type(query)
            try await eventually { store.settled && store.canRun(.deliver) }
            store.deliver()
            try await eventually { grants.count == before + 1 && !store.isDelivering }
            store.dismiss()
            try await openWriter()
        }
        XCTAssertNotNil(runs.first ?? nil)
        XCTAssertEqual(Set(runs).count, 1)
        XCTAssertEqual(store.screen?.referenceListDetail, "The 2 references you cited in Invented Writer since Ibis opened")
        XCTAssertEqual(store.title(.referenceList), "Copy Reference List")
        XCTAssertTrue(store.run(.referenceList))
        try await eventually { grants.count == 3 && !store.isDelivering }
        let list = try XCTUnwrap(grants.last)
        XCTAssertFalse(list.paste)
        XCTAssertEqual(list.text.components(separatedBy: "\n").map { String($0.prefix(4)) }, ["Fen,", "Vale"])
        XCTAssertNotNil(list.rtf)
    }

    @MainActor
    func testNoMatchesDoesNotAdvertisePaste() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library,
                                nativePasteDecision: { _, _, _ in IbisPasted })
        store.present(app: "com.example.invented-writer", name: "Invented Writer", pid: 42)
        defer { store.dismiss() }

        try await eventually { store.settled && store.catalog != nil }
        store.type("lantern")
        try await eventually { store.settled && store.state?.screen.paste == true }

        store.type("zzznevermatched")
        try await eventually { store.settled && store.state?.screen.empty?.kind == .noMatches }
        let screen = try XCTUnwrap(store.state?.screen)
        XCTAssertFalse(screen.paste)
        XCTAssertEqual(screen.barTitle, PickerWords.text(.copyCitation))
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
        store.present(app: "com.example.invented-writer", name: "Invented Writer", pid: 42)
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
        XCTAssertTrue(holding().isSuperset(of: [.citation, .references, .delivery]))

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
        XCTAssertEqual(empty.secondary?.id, .locateLibrary)
        XCTAssertEqual(empty.secondary?.enabled, true)
        XCTAssertNil(store.screen?.searchPrompt)
        XCTAssertTrue(empty.returnRunsPrimary)
    }
}
