import AppKit
import SwiftUI

/// Present mode's own slides; each scene is shown live, under its heading.
enum DemoSlide: Hashable {
    case intro, explainer(Int), outro
}

/// One step of the talk, as the arrow keys move through it.
enum DemoStop: Hashable {
    case slide(DemoSlide), live(DemoTabId)
}

/// The Demo's pretend document: one text view per tab, kept while the demo
/// runs, so switching tabs keeps what each holds. Citations go in at the
/// cursor of the tab the picker opened over, as a paste into that app would.
@MainActor
final class DemoDocument: ObservableObject {
    private var declaration: Demo { SettingsDeclaration.onboarding.demo }
    @Published var selected: DemoTabId = .latex
    @Published var scale: DemoScale = .actual
    @Published var presenting = false
    @Published var exampleTurns = 0
    /// In Present mode, the slide in front of the scenes; none shows the scene live.
    @Published var slide: DemoSlide?
    /// The tab the open picker delivers to.
    var target: DemoTabId?
    private var views: [DemoTabId: NSScrollView] = [:]

    var tabs: [DemoTab] { declaration.tabs }
    var selectedTab: DemoTab? { tabs.first { $0.id == selected } }

    /// The talk, in order: the opening slide, then each scene live, with any
    /// drawn slide that leads into it, then the drawn slides that close, then
    /// the closing slide. The engine's list decides it, so a new slide is one entry.
    var stops: [DemoStop] {
        let explainers = declaration.explainers.enumerated()
        var stops: [DemoStop] = [.slide(.intro)]
        for tab in tabs {
            stops += explainers.filter { $0.element.before == tab.id }.map { .slide(.explainer($0.offset)) }
            stops.append(.live(tab.id))
        }
        stops += explainers.filter { $0.element.before == nil }.map { .slide(.explainer($0.offset)) }
        return stops + [.slide(.outro)]
    }

    var stop: DemoStop { slide.map(DemoStop.slide) ?? .live(selected) }
    var progress: (index: Int, count: Int) { (stops.firstIndex(of: stop) ?? 0, stops.count) }
    var canGoBack: Bool { progress.index > 0 }
    var canGoForward: Bool { progress.index < progress.count - 1 }

    func forward() { if canGoForward { go(stops[progress.index + 1]) } }
    func back() { if canGoBack { go(stops[progress.index - 1]) } }

    /// The one way the talk moves: a short fade, none with Reduce Motion or
    /// when the stage itself is changing, as the talk starts.
    func go(_ stop: DemoStop, fading: Bool = true) {
        let fade: Animation? = !fading || NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
            ? nil : .easeInOut(duration: 0.2)
        withAnimation(fade) {
            switch stop {
            case let .live(tab):
                selected = tab
                slide = nil
            case let .slide(next):
                slide = next
            }
        }
    }

    /// The first slide is in place before the stage changes, so no frame
    /// shows the window between the two.
    func startPresenting() {
        go(.slide(.intro), fading: false)
        if scale.rawValue < DemoScale.presentation.rawValue { scale = .presentation }
        presenting = true
    }

    func stopPresenting() {
        presenting = false
        slide = nil
    }

    func source(for tab: DemoTab) -> String {
        (editor(for: tab).documentView as? NSTextView)?.string ?? ""
    }

    /// The scroll view and text view for a text tab, made once.
    func editor(for tab: DemoTab) -> NSScrollView {
        if let view = views[tab.id] { return view }
        let scroll = NSTextView.scrollableTextView()
        scroll.drawsBackground = false
        scroll.borderType = .noBorder
        scroll.autohidesScrollers = true
        scroll.minMagnification = DemoScale.actual.multiplier
        scroll.maxMagnification = DemoScale.double.multiplier
        guard let text = scroll.documentView as? NSTextView else { return scroll }
        text.isRichText = tab.id == .word
        text.allowsUndo = true
        text.drawsBackground = false
        text.isAutomaticQuoteSubstitutionEnabled = false
        text.isAutomaticDashSubstitutionEnabled = false
        text.isAutomaticSpellingCorrectionEnabled = false
        text.isContinuousSpellCheckingEnabled = false
        text.textContainerInset = NSSize(width: MacLayout.windowInset, height: MacLayout.windowInset)
        text.textColor = .labelColor
        text.font = Self.font(for: tab.id)
        text.typingAttributes = Self.attributes(for: tab.id)
        text.setAccessibilityLabel(SettingsDeclaration.text(tab.title))
        views[tab.id] = scroll
        fill(text, tab: tab)
        return scroll
    }

    /// Puts the tab's starting text back, with the cursor at its end.
    private func fill(_ text: NSTextView, tab: DemoTab) {
        let start = tab.text.map(SettingsDeclaration.text) ?? ""
        text.textStorage?.setAttributedString(NSAttributedString(string: start, attributes: Self.attributes(for: tab.id)))
        text.setSelectedRange(NSRange(location: (start as NSString).length, length: 0))
        text.undoManager?.removeAllActions()
    }

    func reset() {
        for tab in tabs { reset(tab) }
        selected = .latex
    }

    func reset(_ tab: DemoTab) {
        if tab.id == .ai { exampleTurns = 0 }
        if let text = views[tab.id]?.documentView as? NSTextView { fill(text, tab: tab) }
    }

    /// Inserts a granted delivery: the plain text in a code tab, the styled
    /// text in the essay. An entry starts a paragraph of its own.
    func insert(_ grant: PickerDeliverResult, asEntry entry: Bool) -> Bool {
        guard let id = target ?? selectedTab?.id, let tab = tabs.first(where: { $0.id == id }),
              let text = editor(for: tab).documentView as? NSTextView, let storage = text.textStorage else { return false }
        let attributes = Self.attributes(for: id)
        let inserted = NSMutableAttributedString(attributedString: id == .word ? styled(grant, attributes) : NSAttributedString(string: grant.text, attributes: attributes))
        let range = text.selectedRange()
        let before = range.location > 0 ? (storage.string as NSString).substring(with: NSRange(location: range.location - 1, length: 1)) : ""
        let separator = Self.separator(after: before, entry: entry)
        let citationRange = NSRange(location: range.location + separator.utf16.count, length: inserted.length)
        inserted.insert(NSAttributedString(string: separator, attributes: attributes), at: 0)
        guard text.shouldChangeText(in: range, replacementString: inserted.string) else { return false }
        storage.replaceCharacters(in: range, with: inserted)
        text.didChangeText()
        text.setSelectedRange(NSRange(location: range.location + inserted.length, length: 0))
        text.scrollRangeToVisible(text.selectedRange())
        selected = id
        if presenting && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            Task { @MainActor [weak text] in
                guard let text, text.window?.isVisible == true,
                      NSMaxRange(citationRange) <= text.string.utf16.count else { return }
                text.showFindIndicator(for: citationRange)
            }
        }
        return true
    }

    /// What goes between the text before the cursor and an insertion: an entry
    /// starts a paragraph; a citation follows a word after a space, as typing
    /// it would, but sits tight after an opening bracket or LaTeX's tie.
    nonisolated static func separator(after before: String, entry: Bool) -> String {
        guard let last = before.unicodeScalars.last else { return "" }
        if entry { return last == "\n" ? "" : "\n\n" }
        let joins = CharacterSet.alphanumerics.union(.punctuationCharacters).contains(last) && !"([{~".unicodeScalars.contains(last)
        return joins ? " " : ""
    }

    /// The essay keeps the citation's emphasis and takes the document's own type.
    private func styled(_ grant: PickerDeliverResult, _ attributes: [NSAttributedString.Key: Any]) -> NSAttributedString {
        let parsed: NSAttributedString? = grant.rtf.flatMap { rtf in
            NSAttributedString(rtf: Data(rtf.utf8), documentAttributes: nil)
        } ?? grant.html.flatMap { html in
            try? NSAttributedString(data: Data(html.utf8), options: [.documentType: NSAttributedString.DocumentType.html,
                                                                      .characterEncoding: String.Encoding.utf8.rawValue],
                                    documentAttributes: nil)
        }
        guard let parsed else { return NSAttributedString(string: grant.text, attributes: attributes) }
        let result = NSMutableAttributedString(string: parsed.string.trimmingCharacters(in: .newlines), attributes: attributes)
        let body = attributes[.font] as? NSFont ?? Self.font(for: .word)
        parsed.enumerateAttribute(.font, in: NSRange(location: 0, length: min(parsed.length, result.length))) { value, range, _ in
            guard let font = value as? NSFont else { return }
            let traits = font.fontDescriptor.symbolicTraits.intersection([.italic, .bold])
            guard !traits.isEmpty else { return }
            let descriptor = body.fontDescriptor.withSymbolicTraits(body.fontDescriptor.symbolicTraits.union(traits))
            result.addAttribute(.font, value: NSFont(descriptor: descriptor, size: body.pointSize) ?? body, range: range)
        }
        return result
    }

    private static func font(for tab: DemoTabId) -> NSFont {
        let size = NSFont.preferredFont(forTextStyle: .body).pointSize
        switch tab {
        case .word:
            let serif = NSFont.systemFont(ofSize: size + MacLayout.tightSpacing / 2).fontDescriptor.withDesign(.serif)
            return serif.flatMap { NSFont(descriptor: $0, size: size + MacLayout.tightSpacing / 2) } ?? .systemFont(ofSize: size)
        default:
            return .monospacedSystemFont(ofSize: size, weight: .regular)
        }
    }

    private static func attributes(for tab: DemoTabId) -> [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        paragraph.lineHeightMultiple = tab == .word ? 1.3 : 1.15
        return [.font: font(for: tab), .foregroundColor: NSColor.labelColor, .paragraphStyle: paragraph]
    }
}

