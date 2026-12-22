import Foundation
import XCTest
@testable import IbisNative

final class EngineRelayTests: XCTestCase {
    func testInterleavedChannelsKeepRepliesAndChangesSeparate() throws {
        let changed = expectation(description: "settings change")
        let picker = EngineChannelInbox(queue: .main) { change in
            guard case .success = change else { return }
            changed.fulfill()
        }
        let editor = EngineChannelInbox(queue: .main) { _ in }
        try picker.expect(id: 3)
        try editor.expect(id: 3)
        let editorReply = Data(#"{"jsonrpc":"2.0","id":3,"result":"editor"}"#.utf8)
        let pickerReply = Data(#"{"jsonrpc":"2.0","id":3,"result":"picker"}"#.utf8)
        try editor.route(editorReply)
        try picker.route(Data(#"{"jsonrpc":"2.0","method":"ibis/changed","params":{}}"#.utf8))
        try picker.route(pickerReply)
        XCTAssertEqual(try picker.receive(id: 3, until: .now + .seconds(1)), pickerReply)
        XCTAssertEqual(try editor.receive(id: 3, until: .now + .seconds(1)), editorReply)
        wait(for: [changed], timeout: 1)
    }

    func testCancelledChannelDropsLateReplyAndCannotBeReused() throws {
        let inbox = EngineChannelInbox(queue: .main) { _ in }
        try inbox.expect(id: 4)
        inbox.finish(CancellationError())
        try inbox.route(Data(#"{"jsonrpc":"2.0","id":4,"result":true}"#.utf8))
        XCTAssertThrowsError(try inbox.receive(id: 4, until: .now + .seconds(1))) {
            XCTAssertTrue($0 is CancellationError)
        }
        XCTAssertThrowsError(try inbox.expect(id: 5))
    }

    func testReplyForAnotherIDIsRejected() throws {
        let inbox = EngineChannelInbox(queue: .main) { _ in }
        try inbox.expect(id: 5)
        XCTAssertThrowsError(try inbox.route(Data(#"{"jsonrpc":"2.0","id":4,"result":true}"#.utf8)))
    }

    func testReplyAlreadyReadFromPipeSurvivesExit() throws {
        let inbox = EngineChannelInbox(queue: .main) { _ in }
        let reply = Data(#"{"jsonrpc":"2.0","id":5,"result":true}"#.utf8)
        try inbox.expect(id: 5)
        try inbox.route(reply)
        inbox.finish(LinkError.disconnected)
        XCTAssertEqual(try inbox.receive(id: 5, until: .now + .seconds(1)), reply)
    }

    func testChangeCursorRejectsForeignSessionAndOldSequence() {
        var cursor = EngineChangeCursor(.init(changes: [], epoch: 7, sequence: 10, session: "picker"))
        let foreign = Change(epoch: 7, event: .resync, revision: 13, sequence: 13, session: "another picker")
        let current = Change(epoch: 7, event: .resync, revision: 11, sequence: 11, session: "picker")
        XCTAssertFalse(cursor.accept(foreign))
        XCTAssertTrue(cursor.accept(current))
        XCTAssertFalse(cursor.accept(current))
        XCTAssertFalse(cursor.accept(Change(epoch: 7, event: .syncAttention(needed: true), revision: 12,
                                            sequence: 12, session: nil)))
        XCTAssertTrue(cursor.accept(Change(epoch: 7, event: .syncAttention(needed: true), revision: 12,
                                           sequence: 12, session: "picker")))
    }
}
