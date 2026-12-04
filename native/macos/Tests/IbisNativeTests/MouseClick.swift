import AppKit
import XCTest

/// Clicks at a window location. A native button is pressed directly, without AppKit's modal
/// mouse tracking; a button SwiftUI draws itself, such as a bordered one, gets the mouse events.
@MainActor
func click(at location: NSPoint, in window: NSWindow, file: StaticString = #filePath, line: UInt = #line) throws {
    let content = try XCTUnwrap(window.contentView, file: file, line: line)
    let point = content.superview?.convert(location, from: nil) ?? location
    let hit = try XCTUnwrap(content.hitTest(point), "No view at the click location.", file: file, line: line)
    if let button = sequence(first: hit, next: { $0.superview }).first(where: { $0 is NSButton }) as? NSButton {
        button.performClick(nil)
        return
    }
    for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = try XCTUnwrap(NSEvent.mouseEvent(
            with: type, location: location, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1,
            pressure: type == .leftMouseDown ? 1 : 0
        ), file: file, line: line)
        window.sendEvent(event)
    }
}
