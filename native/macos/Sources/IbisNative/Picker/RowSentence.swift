import SwiftUI

extension PickerSentence {
    var text: String { words.map(\.text).joined() }

    /// The found words are heavier as well as marked, so colour is never the only sign.
    func styled(selected: Bool) -> AttributedString {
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
