import AppKit
import Carbon
import XCTest
@testable import IbisNative

final class PickerOpeningTests: XCTestCase {
    func testOpeningFromFinderShowsPicker() {
        XCTAssertTrue(PickerOpening.launch(event: launchEvent(), showRequested: false, pendingToggle: false).shouldShow)
    }

    func testReopeningShowsPicker() {
        XCTAssertTrue(PickerOpening.reopen.shouldShow)
    }

    func testLoginLaunchesStayQuiet() {
        let event = launchEvent()
        event.setParam(NSAppleEventDescriptor(enumCode: AEKeyword(keyAELaunchedAsLogInItem)),
                       forKeyword: AEKeyword(keyAEPropData))
        XCTAssertFalse(PickerOpening.launch(event: event, showRequested: false, pendingToggle: false).shouldShow)
        XCTAssertFalse(PickerOpening.launch(event: nil, showRequested: false, pendingToggle: false).shouldShow)
    }

    func testShowArgumentOpensPickerWithoutAnAppleEvent() {
        XCTAssertTrue(PickerOpening.launch(event: nil, showRequested: true, pendingToggle: false).shouldShow)
    }

    func testQueuedToggleOwnsPickerOpening() {
        XCTAssertFalse(PickerOpening.launch(event: launchEvent(), showRequested: false, pendingToggle: true).shouldShow)
    }

    func testOpeningADocumentDoesNotShowPicker() {
        let event = launchEvent(id: AEEventID(kAEOpenDocuments))
        XCTAssertFalse(PickerOpening.launch(event: event, showRequested: false, pendingToggle: false).shouldShow)
    }

    private func launchEvent(id: AEEventID = AEEventID(kAEOpenApplication)) -> NSAppleEventDescriptor {
        NSAppleEventDescriptor(eventClass: AEEventClass(kCoreEventClass), eventID: id,
                               targetDescriptor: nil, returnID: AEReturnID(kAutoGenerateReturnID),
                               transactionID: AETransactionID(kAnyTransactionID))
    }
}
