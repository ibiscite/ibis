import AppKit

extension NSWindow {
    /// AppKit shrinks a window to a new content controller's own size, which is
    /// a point or so before SwiftUI lays it out.
    func keepSize(showing content: NSViewController) {
        let size = contentRect(forFrameRect: frame).size
        contentViewController = content
        setContentSize(size)
    }
}
