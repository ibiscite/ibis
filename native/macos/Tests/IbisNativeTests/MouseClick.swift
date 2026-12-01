import AppKit
import XCTest

@MainActor
func click(at location: NSPoint, in window: NSWindow, file: StaticString = #filePath, line: UInt = #line) throws {
    let content = try XCTUnwrap(window.contentView, file: file, line: line)
    let point = content.superview?.convert(location, from: nil) ?? location
    let hit = try XCTUnwrap(content.hitTest(point), "No view at the click location.", file: file, line: line)
    let button = try XCTUnwrap(
        sequence(first: hit, next: { $0.superview }).first { $0 is NSButton } as? NSButton,
        "The click location must hit a native button.", file: file, line: line
    )
    // Exercise the button at the hit-tested point without AppKit's modal mouse tracking.
    button.performClick(nil)
}
