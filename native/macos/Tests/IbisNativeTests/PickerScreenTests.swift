import CIbisNative
import Foundation
import XCTest
@testable import IbisNative

final class PickerScreenTests: XCTestCase {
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
