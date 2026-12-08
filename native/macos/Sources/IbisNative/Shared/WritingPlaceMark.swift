import AppKit
import SwiftUI

/// The mark for a place to write, as Welcome's rows and the Demo's document
/// headers show it: the Markdown mark, a typeset LaTeX wordmark, the installed
/// Word's own icon, and system symbols for the rest. Marks are drawn in the
/// ink around them, sized like a symbol at the same text style.
struct WritingPlaceMark: View {
    let place: WritingPlace
    /// The icon column's width the mark spans.
    var width: CGFloat = MacLayout.iconWidth

    var body: some View {
        switch place {
        case .latex: LatexMark(width: width)
        case .markdown: MarkdownMark(width: width)
        case .word:
            if let icon = Self.wordIcon {
                Image(nsImage: icon).resizable().scaledToFit()
            } else {
                Image(systemName: "doc.richtext").imageScale(.large)
            }
        // Google's logo is its trademark: a generic symbol stands for it.
        case .googleDocs: Image(systemName: "globe").imageScale(.large)
        case .anywhere: Image(systemName: "ellipsis.circle").imageScale(.large)
        }
    }

    /// Whether the mark is the app's own coloured icon rather than ink.
    static func isAppIcon(_ place: WritingPlace) -> Bool { place == .word && wordIcon != nil }

    static let wordIcon = NSWorkspace.shared.urlForApplication(withBundleIdentifier: "com.microsoft.Word")
        .map { NSWorkspace.shared.icon(forFile: $0.path) }
}

/// The Markdown mark by Dustin Curtis (github.com/dcurtis/markdown-mark),
/// dedicated to the public domain under CC0: an M and a down arrow in a
/// rounded frame, at the mark's own 208 × 128 proportions.
struct MarkdownMark: View {
    let width: CGFloat

    var body: some View {
        MarkdownShape()
            .fill(style: FillStyle(eoFill: true))
            .frame(width: width, height: width * MarkdownShape.size.height / MarkdownShape.size.width)
            .frame(width: width, height: width)
            .accessibilityHidden(true)
    }
}

/// The mark's frame and glyphs as one even-odd path on its 208 × 128 grid.
private struct MarkdownShape: Shape {
    static let size = CGSize(width: 208, height: 128)

    func path(in rect: CGRect) -> Path {
        var path = Path()
        // The frame: a 10-unit rounded outline.
        path.addRoundedRect(in: CGRect(x: 0, y: 0, width: 208, height: 128), cornerSize: CGSize(width: 20, height: 20))
        path.addRoundedRect(in: CGRect(x: 10, y: 10, width: 188, height: 108), cornerSize: CGSize(width: 10, height: 10))
        // The M.
        path.addLines([CGPoint(x: 30, y: 98), CGPoint(x: 30, y: 30), CGPoint(x: 50, y: 30), CGPoint(x: 70, y: 55),
                       CGPoint(x: 90, y: 30), CGPoint(x: 110, y: 30), CGPoint(x: 110, y: 98), CGPoint(x: 90, y: 98),
                       CGPoint(x: 90, y: 59), CGPoint(x: 70, y: 84), CGPoint(x: 50, y: 59), CGPoint(x: 50, y: 98)])
        path.closeSubpath()
        // The down arrow.
        path.addLines([CGPoint(x: 155, y: 98), CGPoint(x: 125, y: 65), CGPoint(x: 145, y: 65), CGPoint(x: 145, y: 30),
                       CGPoint(x: 165, y: 30), CGPoint(x: 165, y: 65), CGPoint(x: 185, y: 65)])
        path.closeSubpath()
        let scale = min(rect.width / Self.size.width, rect.height / Self.size.height)
        return path.applying(CGAffineTransform(scaleX: scale, y: scale)
            .concatenating(CGAffineTransform(translationX: rect.minX, y: rect.minY)))
    }
}

/// "LaTeX" set as its wordmark is, in a serif: a small raised A after the L
/// and a lowered E between T and X, each letter tucked under its neighbour.
/// Our own typesetting, so it follows the ink and text size around it.
struct LatexMark: View {
    let width: CGFloat

    var body: some View {
        // The wordmark is about 2.6 em wide: one em in the icon column's width.
        let em = width / 2.6
        let serif = Font.system(size: em, weight: .medium, design: .serif)
        let small = Font.system(size: em * 0.72, weight: .medium, design: .serif)
        HStack(alignment: .firstTextBaseline, spacing: 0) {
            Text(verbatim: "L").font(serif)
            Text(verbatim: "A").font(small).baselineOffset(em * 0.22).padding(.leading, -em * 0.36)
            Text(verbatim: "T").font(serif).padding(.leading, -em * 0.15)
            Text(verbatim: "E").font(serif).baselineOffset(-em * 0.22).padding(.leading, -em * 0.1)
            Text(verbatim: "X").font(serif).padding(.leading, -em * 0.12)
        }
        // A Latin wordmark keeps its order in a right-to-left layout.
        .environment(\.layoutDirection, .leftToRight)
        .fixedSize()
        .frame(width: width, height: width)
        .accessibilityHidden(true)
    }
}
