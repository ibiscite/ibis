import AppKit
import SwiftUI

/// A small page in the chosen format: the engine's invented sentence with the
/// citation marked or shown as a footnote, then the bibliography.
struct PickerSamplePage: View {
    @Environment(\.pickerLayout) private var scale
    let sample: PickerFormatSample
    let citation: PickerPeekText
    let entry: PickerPeekText?

    var body: some View {
        page
            .foregroundStyle(Color(nsColor: .textColor))
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, scale.rowPadding)
            .padding(.vertical, scale.spacing)
            .background(Color(nsColor: .textBackgroundColor), in: scale.cardShape)
            .overlay { scale.cardShape.strokeBorder(.separator) }
            .accessibilityElement(children: .combine)
    }

    private var page: some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            PickerPageText(text: sentence)
            if let mark = sample.noteMark {
                Divider()
                PickerPageText(text: footnote(mark))
            }
            if let heading = sample.heading, let entry {
                Text(heading)
                    .font(.system(size: scale.bodyPoints, weight: .semibold, design: .serif))
                    .padding(.top, scale.spacing)
                    .accessibilityAddTraits(.isHeader)
                ForEach(Array(entry.display.nodes.enumerated()), id: \.offset) { _, node in
                    PickerPageText(text: Self.page(node.content, fallback: entry.text, scale: scale,
                                                   hanging: sample.hangingIndent))
                }
                if entry.display.nodes.isEmpty {
                    PickerPageText(text: Self.page([], fallback: entry.text, scale: scale, hanging: sample.hangingIndent))
                }
            }
        }
    }

    private var runs: [DisplayRun] { citation.display.nodes.flatMap(\.content) }

    /// The sentence, with the citation marked as unfocused selected text is, or the note's mark.
    private var sentence: NSAttributedString {
        let text = NSMutableAttributedString(attributedString: Self.page([], fallback: sample.before, scale: scale))
        if let mark = sample.noteMark {
            text.append(Self.page([], fallback: mark, scale: scale, superscript: true))
        } else {
            text.append(Self.page([], fallback: " ", scale: scale))
            let cited = NSMutableAttributedString(attributedString: Self.page(runs, fallback: citation.text, scale: scale))
            cited.addAttribute(.backgroundColor, value: NSColor.unemphasizedSelectedTextBackgroundColor,
                               range: NSRange(location: 0, length: cited.length))
            text.append(cited)
        }
        text.append(Self.page([], fallback: sample.after, scale: scale))
        return text
    }

    private func footnote(_ mark: String) -> NSAttributedString {
        let note = NSMutableAttributedString(attributedString: Self.page([], fallback: mark + " ", scale: scale, small: true))
        let cited = NSMutableAttributedString(attributedString: Self.page(runs, fallback: citation.text, scale: scale, small: true))
        cited.addAttribute(.backgroundColor, value: NSColor.unemphasizedSelectedTextBackgroundColor,
                           range: NSRange(location: 0, length: cited.length))
        note.append(cited)
        return note
    }

    /// The engine's runs in the page's serif face: italics, bold, small caps and scripts kept.
    static func page(_ runs: [DisplayRun], fallback: String, scale: PickerScale, small: Bool = false,
                     superscript: Bool = false, hanging: Bool = false) -> NSAttributedString {
        let size = scale.pointSize(small ? .caption : .body)
        let base = NSFont.systemFont(ofSize: size)
        let serif = base.fontDescriptor.withDesign(.serif).flatMap { NSFont(descriptor: $0, size: size) } ?? base
        let paragraph = NSMutableParagraphStyle()
        // The indent is one icon column, the step the picker's rows take.
        if hanging { paragraph.headIndent = scale.titleInset - scale.rowPadding }
        let parts = runs.isEmpty ? [DisplayRun(bold: nil, italic: nil, script: superscript ? .superscript : nil,
                                              smallCaps: nil, text: fallback, underline: nil)] : runs
        let text = NSMutableAttributedString()
        for run in parts {
            var traits: NSFontDescriptor.SymbolicTraits = []
            if run.bold == true { traits.insert(.bold) }
            if run.italic == true { traits.insert(.italic) }
            let shifted = run.script == .superscript || run.script == .`subscript`
            let pointSize = shifted ? scale.pointSize(.caption) : size
            var descriptor = serif.fontDescriptor.withSymbolicTraits(traits)
            if run.smallCaps == true {
                descriptor = descriptor.addingAttributes([.featureSettings: [[
                    NSFontDescriptor.FeatureKey.typeIdentifier: kLowerCaseType,
                    NSFontDescriptor.FeatureKey.selectorIdentifier: kLowerCaseSmallCapsSelector,
                ]]])
            }
            var attributes: [NSAttributedString.Key: Any] = [
                .font: NSFont(descriptor: descriptor, size: pointSize) ?? serif,
                .foregroundColor: NSColor.textColor,
                .paragraphStyle: paragraph,
            ]
            // As the shelf shifts a script: three points up or down.
            if shifted { attributes[.baselineOffset] = run.script == .superscript ? 3 : -3 }
            if run.underline == true { attributes[.underlineStyle] = NSUnderlineStyle.single.rawValue }
            text.append(NSAttributedString(string: run.text, attributes: attributes))
        }
        return text
    }
}

/// Wrapped page text that keeps AppKit's paragraph styles, such as a hanging indent.
struct PickerPageText: NSViewRepresentable {
    let text: NSAttributedString

    /// Page text keeps its own colours: glass vibrancy would wash out the citation's mark in dark mode.
    final class Field: NSTextField {
        override var allowsVibrancy: Bool { false }
    }

    func makeNSView(context: Context) -> Field {
        let field = Field(wrappingLabelWithString: "")
        field.attributedStringValue = text
        field.isSelectable = true
        field.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        return field
    }

    func updateNSView(_ field: Field, context: Context) {
        if field.attributedStringValue != text { field.attributedStringValue = text }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, nsView field: Field, context: Context) -> CGSize? {
        let width = proposal.width ?? CGFloat(LayoutTokens.pickerFormatPopover)
        // Measure the same cell that draws the paragraph. The attributed
        // string alone misses the field's insets and can clip its final line.
        let bounds = CGRect(x: 0, y: 0, width: width, height: .greatestFiniteMagnitude)
        guard let cell = field.cell else { return nil }
        return CGSize(width: width, height: ceil(cell.cellSize(forBounds: bounds).height))
    }
}
