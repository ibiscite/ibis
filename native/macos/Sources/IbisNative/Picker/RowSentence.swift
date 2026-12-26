import SwiftUI

extension PickerSentence {
    var text: String { words.map(\.text).joined() }

    func styled(selected: Bool) -> AttributedString {
        Self.styled(words, selected: selected)
    }

    static func marked(_ text: String, _ marks: [String]?, selected: Bool) -> AttributedString {
        var line = AttributedString(text)
        for mark in marks ?? [] where !mark.isEmpty {
            var start = line.startIndex
            while let range = line[start...].range(of: mark) {
                line[range].inlinePresentationIntent = .stronglyEmphasized
                line[range].backgroundColor = selected ? .white.opacity(0.16) : Color(nsColor: .systemYellow).opacity(0.34)
                start = range.upperBound
            }
        }
        return line
    }

    /// The found words are heavier as well as marked, so colour is never the only sign.
    static func styled(_ words: [PreviewWireWords], selected: Bool) -> AttributedString {
        var line = AttributedString()
        for word in words {
            var part = AttributedString(word.text)
            if word.found {
                part.inlinePresentationIntent = .stronglyEmphasized
                part.backgroundColor = selected ? .white.opacity(0.16) : Color(nsColor: .systemYellow).opacity(0.34)
            }
            line += part
        }
        return line
    }
}
