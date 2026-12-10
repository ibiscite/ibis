import AppKit
import CIbisNative
import XCTest
@testable import IbisNative

final class PickerNoticeTests: XCTestCase {
    @MainActor
    func testCommandListAndKeysFollowTheCurrentNotice() async throws {
        func checkCommand(_ command: PickerCommand, title: PickerWord, in store: PickerStore) throws {
            let key = try XCTUnwrap(store.key(for: command))
            let name = PickerWords.text(title)
            XCTAssertEqual(store.title(command), name)
            let row = try XCTUnwrap(store.rows.first { $0.command == command })
            XCTAssertEqual(row.title, name)
            XCTAssertEqual(store.action(command)?.keys.first.flatMap(PickerActionKey.init)?.glyph, key.glyph)
            XCTAssertEqual(store.matchingAction(key.key, modifiers: key.modifiers), command)
        }

        let cases: [(NoticePrompt, PickerWord, PickerWord, PickerCommand)] = [
            (.openAtLogin, .loginOfferTurnOn, .loginOfferNotNow, .dismissNotice),
            (.restartToUpdate, .noticeRestartAction, .dismissNotice, .respondToNotice),
        ]
        for (prompt, response, dismissal, command) in cases {
            let fixture = try Fixture()
            try fixture.identifyDaemon()
            let store = PickerStore(engine: fixture.client(), file: fixture.library)
            store.pinnedDestination = ("Invented Writer", IbisPasted)
            var accepted: [NoticePrompt] = []
            store.performNoticeOffer = { accepted.append($0) }
            defer { store.dismiss() }

            store.offerNotices([prompt], completedDeliveries: 3)
            store.present(app: fixture.opening.app)
            try await eventually { store.libraryReady && store.settled }
            // The empty search can reserve the notice line for a teaching tip.
            store.type("lantern")
            try await eventually { store.libraryReady && store.settled && store.engineNotice?.prompt == prompt }

            XCTAssertEqual(store.noticeCommands, [.respondToNotice, .dismissNotice])
            XCTAssertTrue(store.run(.actions))
            try await eventually { store.inPalette && store.settled }
            try checkCommand(.respondToNotice, title: response, in: store)
            try checkCommand(.dismissNotice, title: dismissal, in: store)
            XCTAssertTrue(store.escape())
            try await eventually { !store.inPalette && store.settled }
            let key = try XCTUnwrap(store.key(for: command))
            XCTAssertTrue(store.run(try XCTUnwrap(store.matchingAction(key.key, modifiers: key.modifiers)), repeating: true))
            XCTAssertEqual(store.engineNotice?.prompt, prompt)
            XCTAssertTrue(store.run(command))
            try await eventually { store.settled && store.engineNotice?.prompt != prompt }
            XCTAssertTrue(store.noticeCommands.isEmpty)
            XCTAssertTrue(store.run(.actions))
            try await eventually { store.inPalette && store.settled }
            XCTAssertFalse(store.rows.contains { $0.command == .respondToNotice || $0.command == .dismissNotice })
            XCTAssertEqual(accepted, command == .respondToNotice ? [prompt] : [])
            store.dismiss()
            try await store.waitForDismissal()
        }
    }

    @MainActor
    func testEveryReturnDoesWhatTheFooterSaid() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        var decision = IbisNoPermission
        var grants: [Bool] = []
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { grant in
            grants.append(grant.plan.action == .paste)
            return 0
        }, nativePasteDecision: { _, _, _ in decision })
        defer { store.dismiss() }
        let paste = PickerWords.text(.paste, "TextEdit")

        store.present(app: "com.apple.TextEdit", name: "TextEdit", pid: 42)
        try await eventually { store.libraryReady && store.settled }
        store.type("lantern")
        try await eventually { store.settled && store.canRun(.deliver) }
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))

        // Access arrives after the footer said Copy; every clipboard write then fails.
        decision = IbisPasted
        store.deliver()
        try await eventually { grants.count == 1 }
        // Return again the moment the first finishes, while the footer is still catching up.
        while store.isDelivering { await Task.yield() }
        let shown = store.deliveryTitle
        XCTAssertFalse(store.settled, "The footer is still waiting for the engine")
        store.deliver()
        try await eventually { grants.count == 2 && !store.isDelivering && !store.returnPending }
        XCTAssertEqual(grants, [false, shown == paste], "Footer said \(shown)")

        try await eventually(details: "The open picker must show the paste the next Return does.") {
            store.settled && store.deliveryTitle == paste
        }
        store.deliver()
        try await eventually { grants.count == 3 && !store.isDelivering }
        XCTAssertEqual(grants.last, true)
    }

    @MainActor
    func testOptionReturnDeliversBeforeShownReplyAndIgnoresItsDisconnect() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        var grants: [Bool] = []
        let (reply, releaseReply) = AsyncStream<Void>.makeStream()
        var waitingForReply = false
        let store = PickerStore(engine: fixture.client(), file: fixture.library, writeCitation: { grant in
            grants.append(grant.plan.action == .paste)
            return 1
        }, acknowledgeNoticeShown: { _ in
            waitingForReply = true
            var response = reply.makeAsyncIterator()
            _ = await response.next()
            throw DaemonError.changed
        }, nativePasteDecision: { _, _, _ in IbisPasted })
        defer {
            releaseReply.finish()
            store.dismiss()
        }

        store.offerNotices([.openAtLogin], completedDeliveries: 3)
        store.present(app: fixture.opening.app, name: "Invented Writer", pid: 42)
        try await eventually { store.libraryReady && store.settled }
        store.type("lantern")
        try await eventually { store.settled && store.canRun(.deliver) }
        let notice = try XCTUnwrap(store.engineNotice)
        XCTAssertEqual(notice.prompt, .openAtLogin)
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.paste, "Invented Writer"))

        store.noticeShown(notice)
        store.setOptionHeld(true)
        XCTAssertEqual(store.deliveryTitle, PickerWords.text(.copyCitation))
        store.deliver(copyOnly: store.optionHeld)
        XCTAssertTrue(store.isDelivering)
        XCTAssertFalse(store.returnPending)

        try await eventually(details: "Copy must finish while the shown-notice reply is pending.") {
            grants == [false] && waitingForReply && !store.isDelivering
        }
        releaseReply.finish()
        try await store.waitForDismissal()
        XCTAssertNil(store.clientProblem)
        XCTAssertFalse(store.returnPending)
        XCTAssertEqual(grants, [false])
        store.dismiss()
        try await store.waitForDismissal()
    }

    @MainActor
    func testAStagedUpdateOffersRestartUntilItIsGone() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("Invented Writer", IbisPasted)
        defer { store.dismiss() }
        store.offerUpdate(true)
        store.present(app: fixture.opening.app)
        try await eventually { store.libraryReady && store.settled }
        store.type("lantern")
        try await eventually { store.libraryReady && store.settled && store.engineNotice?.prompt == .restartToUpdate }
        store.dismiss()
        try await store.waitForDismissal()

        store.offerUpdate(false)
        store.present(app: fixture.opening.app)
        try await eventually { store.libraryReady && store.settled && store.query == "lantern" }
        XCTAssertNotEqual(store.engineNotice?.prompt, .restartToUpdate)
    }

    /// A crash report is answered only once it is on the clipboard, the answer
    /// outlasts a relaunch, and the next crash's report is offered again.
    @MainActor
    func testACrashReportStaysOfferedUntilCopiedAndTheNextCrashIsOffered() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let first = CrashReport(url: URL(fileURLWithPath: "/invented/IbisNative-first.ips"),
                                date: Date(timeIntervalSince1970: 1_700_000_000))
        let next = CrashReport(url: URL(fileURLWithPath: "/invented/IbisNative-next.ips"),
                               date: first.date.addingTimeInterval(60))
        var copies: [URL] = []
        var clipboardWorks = false
        func launch() -> PickerStore {
            let store = PickerStore(engine: fixture.client(), file: fixture.library)
            store.pinnedDestination = ("Invented Writer", IbisPasted)
            store.copyCrashReport = { copies.append($0.url); return clipboardWorks }
            return store
        }
        func open(_ store: PickerStore) async throws {
            store.present(app: fixture.opening.app)
            try await eventually { store.libraryReady && store.settled }
            store.type("lantern")
            try await eventually { store.settled && store.canRun(.deliver) }
        }

        let store = launch()
        store.offerCrashReport(first)
        try await open(store)
        try await eventually { store.settled && store.engineNotice?.prompt == .crashReport }
        let offer = try XCTUnwrap(store.engineNotice)
        store.actOnNotice(offer)
        XCTAssertNotNil(store.clientProblem, "a failed copy says so")
        try await eventually { store.settled }
        XCTAssertEqual(store.engineNotice?.prompt, .crashReport, "a report that was not copied stays offered")

        clipboardWorks = true
        store.actOnNotice(offer)
        try await eventually { store.settled && store.engineNotice?.prompt != .crashReport }
        XCTAssertEqual(copies, [first.url, first.url])
        store.dismiss()
        try await store.waitForDismissal()

        // Relaunched with the same report on disk: answered, it is not offered again.
        let relaunched = launch()
        defer { relaunched.dismiss() }
        relaunched.offerCrashReport(first)
        try await open(relaunched)
        relaunched.dismiss()
        try await relaunched.waitForDismissal()
        try await open(relaunched)
        XCTAssertNotEqual(relaunched.engineNotice?.prompt, .crashReport)
        // Ibis crashed again: the next report is offered.
        relaunched.offerCrashReport(next)
        try await eventually { relaunched.settled && relaunched.engineNotice?.prompt == .crashReport }
    }

    @MainActor
    func testShownOfferSkipsNextOpeningAndAcceptedActionSurvivesDismissal() async throws {
        let fixture = try Fixture()
        try fixture.identifyDaemon()
        let store = PickerStore(engine: fixture.client(), file: fixture.library)
        store.pinnedDestination = ("Invented Writer", IbisPasted)
        store.offerNotices([.openAtLogin], completedDeliveries: 3)
        var accepted: [NoticePrompt] = []
        store.performNoticeOffer = { accepted.append($0) }
        defer { store.dismiss() }

        func open() async throws {
            store.present(app: fixture.opening.app)
            try await eventually { store.libraryReady && store.settled }
            store.type("lantern")
            try await eventually { store.settled && store.canRun(.deliver) }
        }

        try await open()
        let first = try XCTUnwrap(store.engineNotice)
        XCTAssertEqual(first.prompt, .openAtLogin)
        store.noticeShown(first)
        try await eventually { store.settled }
        store.dismiss()

        try await open()
        XCTAssertNil(store.engineNotice?.prompt)
        store.dismiss()

        try await open()
        let next = try XCTUnwrap(store.engineNotice)
        XCTAssertEqual(next.prompt, .openAtLogin)
        store.actOnNotice(next)
        store.dismiss()
        try await eventually { accepted == [.openAtLogin] }

        try await open()
        XCTAssertNil(store.engineNotice?.prompt)
        XCTAssertEqual(accepted, [.openAtLogin])
    }
}
