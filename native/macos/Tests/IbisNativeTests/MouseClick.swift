import AppKit
import XCTest

/// Clicks a window point with real mouse events, so SwiftUI buttons answer as they would to a pointer.
@MainActor
func click(at location: NSPoint, in window: NSWindow, file: StaticString = #filePath, line: UInt = #line) throws {
    for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = try XCTUnwrap(NSEvent.mouseEvent(
            with: type, location: location, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber, context: nil, eventNumber: 0, clickCount: 1, pressure: 1
        ), file: file, line: line)
        window.sendEvent(event)
    }
}
