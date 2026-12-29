import AppKit
import CIbisNative
import CoreGraphics
import XCTest
@testable import IbisNative

final class PickerNoticeTests: XCTestCase {
    @MainActor
    func testEveryReturnDoesWhatTheFooterSaid() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opening = try await engine.openWhenRead(fixture.opening).revision
        let scene = try await engine.find("north", in: opening)
        let button = try XCTUnwrap(scene.main)
        let main = try XCTUnwrap(scene.buttons.first { $0.id == button })
        XCTAssertNil(main.off)
        XCTAssertTrue(main.keys.contains { $0.key == "Return" })
        try await engine.press(button, in: scene)
        let task = try await engine.nextTask(in: opening)
        guard case let .deliver(delivery) = task.task else { return XCTFail("Expected delivery") }
        XCTAssertEqual(delivery.text, scene.citation?.text)
        XCTAssertEqual(delivery.action, .copy)
        try await engine.pickerInput(PickerDoneMethod.self, .init(id: task.id, outcome: .delivered(effect: .writeFailed, word: nil)))
        let failed = try await engine.draw(in: opening, after: scene.number) { !$0.says.isEmpty }
        XCTAssertFalse(try XCTUnwrap(failed.says.first).text.isEmpty)
        XCTAssertEqual(failed.citation?.references, scene.citation?.references)
        for id in failed.says.flatMap(\.buttons) {
            XCTAssertTrue(failed.buttons.contains { $0.id == id })
        }
    }

    @MainActor
    func testAnUnconfirmedCopyRequiresThePersonsDecisionAndNoSecondTask() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let engine = fixture.client()
        let opening = try await engine.openWhenRead(fixture.opening).revision
        let scene = try await engine.find("bridges", in: opening)
        try await engine.press("copy", in: scene)
        let task = try await engine.nextTask(in: opening)
        let effect = DeliveryEffect.unknown(uncertainty: .noAnswer)
        try await engine.pickerInput(PickerDoneMethod.self, .init(id: task.id, outcome: .delivered(effect: effect, word: nil)))
        let question = try await engine.draw(in: opening, after: scene.number) { $0.buttons.contains { $0.id == "arrived" } }
        XCTAssertTrue(question.says.contains { $0.buttons.contains("arrived") })
        XCTAssertEqual(question.citation?.references, scene.citation?.references)
        try await engine.press("arrived", in: question)
        // A drawing that was already on its way may come first. It offers nothing the engine would insert again.
        _ = try await engine.draw(in: opening, after: question.number) { $0.citation == nil }
    }

    func testAnnouncementsDropStaleResultsWhenTypingMovesOn() {
        let announcement = PickerSpeech(query: "north", immediate: ["Copy stopped"], count: "2", selection: "North", delay: .zero)
        XCTAssertNil(announcement.text(query: "north", isKey: false))
        XCTAssertEqual(announcement.text(query: "north", isKey: true), "Copy stopped\n2\nNorth")
        XCTAssertEqual(announcement.text(query: "bridges", isKey: true), "Copy stopped")
    }
}
