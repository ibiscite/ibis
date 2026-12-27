import SwiftUI

/// What the person writes in the introduction, with their citations in it.
enum CitedWords {
    struct Line {
        /// With a place for the citation.
        let sentence: String
        let citation: String?
        /// The line the caret waits in.
        let current: Bool

        var spoken: String {
            guard let citation else { return SettingsDeclaration.parts(sentence).before }
            return sentence.replacingOccurrences(of: "{IBIS_VALUE}", with: citation)
        }
    }

    /// The first sentence, which the opening shows too.
    static var first: String {
        SettingsDeclaration.text(SettingsDeclaration.onboarding.moments.lazy.compactMap(\.sentence).first ?? "")
    }

    static func text(_ lines: [Line]) -> Text {
        lines.enumerated().reduce(Text(verbatim: "")) { text, entry in
            let (index, line) = entry
            let parts = SettingsDeclaration.parts(line.sentence)
            let start = index == 0 ? "" : " "
            guard let citation = line.citation else {
                // Nothing cited yet: the sentence stops where the citation goes.
                let caret = Text(verbatim: line.current ? "|" : "").foregroundStyle(Color.accentColor)
                return Text("\(text)\(Text(verbatim: start + parts.before.trimmingCharacters(in: .whitespaces)))\(caret)")
            }
            // A line never breaks just inside the bracket.
            let cited = Text(verbatim: citation.replacing("(", with: "(\u{2060}")).customAttribute(Citation(current: line.current))
            let end = Text(verbatim: parts.after).customAttribute(AfterCitation())
            return Text("\(text)\(Text(verbatim: start + parts.before))\(cited)\(end)")
        }
    }
}

/// The practice page's text, and its reference list once a style is chosen.
struct WelcomeSheet: View {
    let lines: [CitedWords.Line]
    let references: [DocumentEntry]
    /// How this place sets its words.
    let design: Font.Design
    /// The style can be changed below, so the page keeps one height.
    let choosesStyle: Bool
    let dips: Int
    @ScaledMetric private var styledHeight: CGFloat = 172
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapPage) {
            CitedWords.text(lines)
                .keyframeAnimator(initialValue: LandingInk.rest, trigger: reduceMotion ? 0 : dips) { [reduceMotion] text, strength in
                    text.textRenderer(LandingInk(strength: reduceMotion ? LandingInk.rest : strength))
                } keyframes: { _ in
                    KeyframeTrack {
                        LinearKeyframe(0.36, duration: 0.04)
                        LinearKeyframe(0.36, duration: 0.3)
                        CubicKeyframe(LandingInk.rest, duration: 0.7)
                    }
                }
                .font(.system(design == .monospaced ? .title2 : .title, design: design))
                .accessibilityLabel(lines.map(\.spoken).joined(separator: " "))
                .lineSpacing(DesignTokens.gapTight)
                .frame(maxWidth: .infinity, alignment: .leading)
            if !references.isEmpty { list }
        }
        .textSelection(.enabled)
        .frame(minHeight: choosesStyle ? styledHeight : 0, alignment: .top)
        .padding(.horizontal, WelcomeLayout.paperMargin - DesignTokens.gapGroup)
        .padding(.vertical, DesignTokens.gapSection)
    }

    private var list: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            Text(SettingsDeclaration.text(SettingsDeclaration.onboarding.references))
                .font(.system(.title3, design: design).weight(.semibold))
                .accessibilityAddTraits(.isHeader)
            ForEach(references.indices, id: \.self) { index in
                let entry = references[index]
                HStack(alignment: .firstTextBaseline, spacing: DesignTokens.gapRelated) {
                    if !entry.margin.isEmpty { runs(entry.margin) }
                    runs(entry.content).frame(maxWidth: .infinity, alignment: .leading)
                }
                .font(.system(.callout, design: design))
            }
        }
    }

    private func runs(_ runs: [DisplayRun]) -> Text {
        runs.reduce(Text(verbatim: "")) { text, run in
            var piece = Text(verbatim: run.text)
            if run.italic == true { piece = piece.italic() }
            if run.bold == true { piece = piece.bold() }
            return Text("\(text)\(piece)")
        }
    }
}

private struct Citation: TextAttribute {
    let current: Bool
}

private struct AfterCitation: TextAttribute {}

extension Text.Layout {
    /// The room the current citation takes.
    var cited: CGRect? {
        let runs = flatMap { line in line.filter { $0[Citation.self]?.current == true }.map(\.typographicBounds.rect) }
        return runs.first.map { runs.dropFirst().reduce($0) { $0.union($1) } }
    }
}

/// What was just cited stays softly marked until the next step.
struct LandingInk: TextRenderer {
    static let rest = 0.16
    let strength: Double
    /// Before the citation lands its sentence waits without it.
    var shown = 1.0
    var animatableData: Double {
        get { shown }
        set { shown = newValue }
    }

    func draw(layout: Text.Layout, in context: inout GraphicsContext) {
        var landing = context
        landing.opacity = shown
        for line in layout {
            let cited = line.filter { $0[Citation.self]?.current == true }.map(\.typographicBounds.rect)
            if let first = cited.first {
                let rect = cited.dropFirst().reduce(first) { $0.union($1) }.insetBy(dx: -3, dy: -1)
                landing.fill(Path(roundedRect: rect, cornerRadius: DesignTokens.radiusControl), with: .color(.accentColor.opacity(strength)))
            }
            for run in line {
                if run[Citation.self] != nil || run[AfterCitation.self] != nil { landing.draw(run) } else { context.draw(run) }
            }
        }
    }
}
