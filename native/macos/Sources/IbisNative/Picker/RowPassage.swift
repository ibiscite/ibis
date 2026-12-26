import SwiftUI

/// How much each result shows: one line, two, or three with a sentence from the paper.
enum RowSize: CaseIterable {
    case small, medium, large

    init(_ density: Density) { self = density == .compact ? .small : .medium }
}

/// The sentence a search found inside a paper, with the words it matched, and the page it is on.
struct RowPassage: Equatable {
    let words: [PreviewWireWords]
    var page: String?

    var text: String { words.map(\.text).joined() }

    /// The found words are heavier as well as marked, so colour is never the only sign.
    func styled(selected: Bool) -> AttributedString {
        var line = AttributedString()
        for word in words {
            var part = AttributedString(word.text)
            if word.found {
                part.inlinePresentationIntent = .stronglyEmphasized
                part.backgroundColor = selected ? .white.opacity(0.24) : Color(nsColor: .systemYellow).opacity(0.34)
            }
            line += part
        }
        return line
    }
}
