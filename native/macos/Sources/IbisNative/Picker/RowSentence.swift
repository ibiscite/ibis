import SwiftUI

extension PickerSentence {
    var text: String { words.map(\.text).joined() }

    func styled(selected: Bool) -> AttributedString {
        Self.styled(words, selected: selected)
    }

    static func marked(_ text: String, _ marks: [PickerMark]?, selected: Bool) -> AttributedString {
        var line = AttributedString(text)
        guard let mark = marks?.first(where: { $0.line.unicodeScalars.elementsEqual(text.unicodeScalars) }) else { return line }
        for span in mark.ranges {
            let scalars = line.unicodeScalars
            guard let start = scalars.index(scalars.startIndex, offsetBy: Int(span.start), limitedBy: scalars.endIndex),
                  let end = scalars.index(scalars.startIndex, offsetBy: Int(span.end), limitedBy: scalars.endIndex),
                  start < end else { continue }
            line[start..<end].inlinePresentationIntent = .stronglyEmphasized
            line[start..<end].backgroundColor = selected ? .white.opacity(0.16) : Color(nsColor: .systemYellow).opacity(0.34)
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
