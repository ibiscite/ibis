import AppKit
import Combine
import PDFKit
import SwiftUI
import UniformTypeIdentifiers
import WebKit

/// The Ibis Demo window: the pretend document with its tabs, and the tour
/// beside it. The shortcut, or Cite in the toolbar, opens the demo's own
/// picker over it; closing the window ends the demo.
@MainActor
final class DemoWindow: NSWindowController, NSWindowDelegate {
    private var slideAppearance: AnyCancellable?
    let session: DemoSession
    private let ended: () -> Void
    private let replace: (DemoWindow, URL?) -> Void
    private(set) var notes: NSPanel?

    init(session: DemoSession, shortcut: @escaping () -> String?,
         replace: @escaping (DemoWindow, URL?) -> Void, ended: @escaping () -> Void) {
        self.session = session
        self.ended = ended
        self.replace = replace
        let window = NSWindow(contentRect: NSRect(origin: .zero, size: DemoMetrics.size),
                              styleMask: [.titled, .closable, .miniaturizable, .resizable, .fullSizeContentView],
                              backing: .buffered, defer: false)
        super.init(window: window)
        let content = NSHostingController(rootView: DemoRoot(
            document: session.document, tour: session.tour, session: session, shortcut: shortcut,
            cite: { [weak self] in self?.summon() },
            reset: { [weak session] in session?.reset() },
            fit: { [weak self] scale in self?.grow(for: scale) },
            toggleNotes: { [weak self] in self?.toggleNotes() },
            dismissNotes: { [weak self] in self?.notes?.orderOut(nil) },
            chooseLibrary: { [weak self] in self?.chooseLibrary() },
            useSamples: { [weak self] in if let self { self.replace(self, nil) } },
            end: { [weak window] in window?.performClose(nil) },
            fullScreen: { [weak window] on in
                // Presenting fills the screen, so the Dock and menu bar step aside
                // until it ends.
                guard let window, on != window.styleMask.contains(.fullScreen) else { return }
                window.toggleFullScreen(nil)
            }
        ))
        content.sizingOptions = []
        // SwiftUI owns the title, subtitle and toolbar.
        content.sceneBridgingOptions = [.title, .toolbars]
        window.contentViewController = content
        window.title = SettingsDeclaration.text(SettingsDeclaration.onboarding.demo.title)
        window.toolbarStyle = .unified
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.contentMinSize = DemoMetrics.minimumSize
        // A slide's scarlet takes the dark title bar and toolbar, so they stay legible.
        let document = session.document
        slideAppearance = document.$slide.combineLatest(document.$presenting)
            .sink { [weak window] slide, presenting in
                window?.appearance = presenting && slide != nil ? NSAppearance(named: .darkAqua) : nil
            }
        window.setContentSize(DemoMetrics.size)
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.center()
    }

    required init?(coder: NSCoder) { nil }

    /// The demo answers the opening shortcut while its window is in front, or its picker is open.
    var answersShortcut: Bool { window?.isKeyWindow == true || session.pickerIsOpen || session.foregroundWord != nil }

    func summon() { session.summon(over: window) }
    func togglePicker() { session.togglePicker(over: window) }

    func toggleNotes() {
        if let notes {
            if notes.isVisible { notes.orderOut(nil) } else { notes.orderFront(nil) }
            return
        }
        guard let window else { return }
        let size = CGSize(width: DemoMetrics.tourWidth + MacLayout.formInset * 2,
                          height: MacLayout.settingsRowHeight * 4)
        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: size),
                            styleMask: [.titled, .closable, .resizable, .utilityWindow, .nonactivatingPanel],
                            backing: .buffered, defer: false)
        let declaration = SettingsDeclaration.onboarding.demo
        let content = NSHostingController(rootView: DemoPresenterNotes(document: session.document, session: session))
        content.sizingOptions = []
        panel.contentViewController = content
        panel.title = SettingsDeclaration.text(declaration.presenterNotes)
        panel.titleVisibility = .hidden
        panel.isFloatingPanel = true
        panel.hidesOnDeactivate = false
        panel.isReleasedWhenClosed = false
        panel.collectionBehavior.insert(.fullScreenAuxiliary)
        panel.contentMinSize = size
        if let area = window.screen?.visibleFrame {
            let frameSize = panel.frameRect(forContentRect: CGRect(origin: .zero, size: size)).size
            panel.setFrame(PanelPlacement.beside(size: frameSize, anchor: window.frame, within: area), display: false)
        }
        notes = panel
        panel.orderFront(nil)
    }

    private func grow(for scale: DemoScale) {
        guard let window, let area = window.screen?.visibleFrame, !window.styleMask.contains(.fullScreen) else { return }
        let frame = window.frame
        let ideal = window.frameRect(forContentRect: CGRect(origin: .zero, size: DemoMetrics.size)).size
        let width = min(max(frame.width, ideal.width * scale.multiplier), area.width)
        let height = min(max(frame.height, ideal.height * scale.multiplier), area.height)
        let origin = CGPoint(x: min(max(frame.midX - width / 2, area.minX), area.maxX - width),
                             y: min(max(frame.maxY - height, area.minY), area.maxY - height))
        window.setFrame(CGRect(origin: origin, size: CGSize(width: width, height: height)), display: true)
    }

    private func chooseLibrary() {
        guard let window else { return }
        let sheet = NSOpenPanel()
        sheet.allowedContentTypes = [.json] + ["bib", "csljson"].compactMap { UTType(filenameExtension: $0) }
        sheet.beginSheetModal(for: window) { [weak self] response in
            guard response == .OK, let self, let file = sheet.url else { return }
            self.replace(self, file)
        }
    }

    func reportImportFailure() {
        guard let window else { return }
        let alert = NSAlert()
        alert.messageText = SettingsDeclaration.text(SettingsDeclaration.onboarding.demo.libraryImportFailed)
        alert.beginSheetModal(for: window)
    }

    func windowWillClose(_ notification: Notification) {
        notes?.close()
        notes = nil
        session.end()
        ended()
    }
}

enum DemoScale: Int, CaseIterable {
    case actual = 100, larger = 125, presentation = 150, double = 200

    var multiplier: CGFloat { CGFloat(rawValue) / 100 }
    var label: String { Double(multiplier).formatted(.percent.precision(.fractionLength(0))) }
}

/// The window's sizes, from the shared spacing: the document is a readable
/// column wide, the tour a sidebar's width.
enum DemoMetrics {
    /// The Ibis window's size, widened by the tour beside the document.
    static let size = CGSize(width: MacLayout.homeSize.width + tourWidth / 2, height: MacLayout.homeSize.height + MacLayout.appIconWidth * 3)
    static let minimumSize = CGSize(width: MacLayout.homeMinimumSize.width + tourWidth / 2, height: MacLayout.homeMinimumSize.height + MacLayout.appIconWidth * 2)
    static let tourWidth = MacLayout.settingsFieldWidth + MacLayout.appIconWidth * 2
    /// The essay's page: a readable measure of serif text.
    static let pageWidth = MacLayout.settingsFieldWidth * 2 + MacLayout.windowInset * 2

    static func stageInset(height: CGFloat, scale: CGFloat) -> CGFloat {
        max(MacLayout.formInset * scale * 2, height / 6)
    }
}

private struct DemoRoot: View {
    @ObservedObject var document: DemoDocument
    @ObservedObject var tour: DemoTour
    @ObservedObject var session: DemoSession
    let shortcut: () -> String?
    let cite: () -> Void
    let reset: () -> Void
    let fit: (DemoScale) -> Void
    let toggleNotes: () -> Void
    let dismissNotes: () -> Void
    let chooseLibrary: () -> Void
    let useSamples: () -> Void
    let end: () -> Void
    let fullScreen: (Bool) -> Void
    private var declaration: Demo { SettingsDeclaration.onboarding.demo }
    private var text: (String) -> String { SettingsDeclaration.text }

    private var scale: CGFloat { document.scale.multiplier }
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @Environment(\.colorScheme) private var colorScheme

    var body: some View {
        GeometryReader { geometry in
            let stageTop = document.presenting ? DemoMetrics.stageInset(height: geometry.size.height, scale: scale) : 0
            HStack(spacing: 0) {
                VStack(spacing: 0) {
                    if document.presenting, let slide = document.slide {
                        DemoSlideView(slide: slide, declaration: declaration, scale: scale, shortcut: shortcut(),
                                      forward: document.forward, back: document.back,
                                      end: {
                                          document.presenting = false
                                          fullScreen(false)
                                      })
                            .id(slide)
                            .transition(reduceMotion ? .opacity : AnyTransition(BlurReplaceTransition(configuration: .downUp)))
                    } else if let tab = document.selectedTab {
                        if tab.id == .ai {
                            DemoConversation(document: document, declaration: declaration, stageTop: stageTop)
                        } else if tab.manuscript != nil {
                            DemoSceneView(session: session, tab: tab, scale: scale, stageTop: stageTop).id(tab.id)
                        } else {
                            DemoEditor(document: document, tab: tab, stageTop: stageTop)
                        }
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .animation(reduceMotion ? nil : .smooth, value: document.slide)
                .overlay(alignment: .bottom) {
                    if document.presenting { presentingFooter }
                }
                .overlay {
                    if let file = session.preview {
                        DemoOutputPreview(file: file, scale: scale, stageTop: stageTop) { session.preview = nil }
                    }
                }
                if !document.presenting {
                    Divider()
                    DemoTourView(declaration: declaration, tour: tour, shortcut: shortcut(), reset: reset)
                        .frame(width: min(DemoMetrics.tourWidth * scale, geometry.size.width / 2))
                }
            }
            .macTextStyle(.body)
            .environment(\.pickerScale, document.scale == .actual ? nil : PickerScale(.smaller, magnification: scale))
        }
        .navigationTitle(text(declaration.title))
        .navigationSubtitle(document.presenting ? "" : text(session.usesSamples ? declaration.library : declaration.libraryCopy))
        .onChange(of: document.scale, initial: true) { old, new in
            if new != .actual, new.rawValue >= old.rawValue { fit(new) }
            if new == .actual { session.store.resetSize() } else { session.store.changeSize(2) }
        }
        .onChange(of: document.presenting) { _, presenting in
            if !presenting {
                dismissNotes()
                session.preview = nil
            }
        }
        .onChange(of: document.selected) { session.preview = nil }
        .toolbar {
            // Separate items, so each control keeps its own accessibility label.
            ToolbarItemGroup(placement: .principal) {
                if document.presenting { sceneNavigation }
                scenes
            }
            ToolbarItemGroup(placement: .primaryAction) {
                if let tab = document.selectedTab, tab.app != nil {
                    if !(tab.id == .word && document.presenting && session.wordAvailable) {
                        Button(text(declaration.cite), action: cite)
                            .help(shortcut().map { "\(text(declaration.cite))  \($0)" } ?? text(declaration.cite))
                    }
                    if let action = tab.action {
                        Button {
                            Task { await session.openExternal(tab) }
                        } label: {
                            Text(text(action))
                                .opacity(session.externalWorking ? 0 : 1)
                                .overlay {
                                    if session.externalWorking { ProgressView().controlSize(.small) }
                                }
                        }
                        .disabled(session.externalWorking)
                        .accessibilityLabel(text(action))
                        .help(text(action))
                    }
                }
                if document.presenting {
                    Button(text(declaration.presenterNotes), systemImage: "note.text", action: toggleNotes)
                        .labelStyle(.iconOnly)
                        .help(text(declaration.presenterNotes))
                } else {
                    Menu {
                        Button(text(declaration.library), action: useSamples).disabled(session.usesSamples)
                        Button(text(declaration.chooseLibraryCopy), action: chooseLibrary)
                    } label: {
                        Label(text(declaration.chooseLibraryCopy), systemImage: "books.vertical")
                    }
                }
                Menu {
                    Picker(text("look-text-size"), selection: $document.scale) {
                        ForEach(DemoScale.allCases, id: \.self) { option in Text(option.label).tag(option) }
                    }
                } label: {
                    Label(document.scale.label, systemImage: "textformat.size")
                }
                .accessibilityLabel(text("look-text-size"))
                .accessibilityValue(document.scale.label)
                Button(text(document.presenting ? declaration.endPresentation : declaration.present)) {
                    document.presenting.toggle()
                    document.slide = document.presenting ? .intro : nil
                    fullScreen(document.presenting)
                    if document.presenting, document.scale.rawValue < DemoScale.presentation.rawValue {
                        document.scale = .presentation
                    }
                }
                if !document.presenting { Button(text(declaration.end), action: end) }
            }
        }
    }

    private var scenes: some View {
        Picker(text(declaration.scene), selection: Binding(get: { document.selected }, set: { tab in
            document.selected = tab
            document.slide = nil
        })) {
            ForEach(declaration.tabs, id: \.id) { tab in Text(text(tab.title)).tag(tab.id) }
        }
        .pickerStyle(.menu)
        .labelsHidden()
        .accessibilityLabel(text(declaration.scene))
        .help(text(declaration.scene))
    }

    /// Under the stage while presenting: on a live editor scene, the key that
    /// cites; always, dots for where the talk is.
    private var presentingFooter: some View {
        VStack(spacing: MacLayout.spacing * scale) {
            if document.slide == nil, let tab = document.selectedTab, tab.app != nil, let keys = shortcut() {
                HStack(spacing: MacLayout.spacing) {
                    Text(text(declaration.cite)).fontWeight(.semibold)
                    PickerKeycap(glyph: keys)
                }
                .padding(.horizontal, MacLayout.columnGap * scale)
                .padding(.vertical, MacLayout.tightSpacing * scale)
                .glassEffect(.regular, in: Capsule())
                .accessibilityElement(children: .combine)
            }
            // A slim bar, as a video's progress: decoration, not text.
            let progress = document.progress
            let width = DemoMetrics.pageWidth * scale / 3
            Capsule().fill(.quaternary)
                .frame(width: width, height: MacLayout.tightSpacing * scale)
                .overlay(alignment: .leading) {
                    Capsule().fill(.secondary)
                        .frame(width: width * CGFloat(progress.index + 1) / CGFloat(progress.count))
                }
                .animation(reduceMotion ? nil : .smooth, value: progress.index)
            .accessibilityHidden(true)
        }
        .padding(.bottom, MacLayout.formInset * scale)
        .environment(\.colorScheme, document.slide == nil ? colorScheme : .dark)
        .allowsHitTesting(false)
    }

    private var sceneNavigation: some View {
        ControlGroup {
            Button(text(declaration.previousScene), systemImage: "chevron.backward") { document.back() }
                .keyboardShortcut("[", modifiers: [.command, .shift])
                .help(text(declaration.previousScene))
                .disabled(!document.canGoBack)
            Button(text(declaration.nextScene), systemImage: "chevron.forward") { document.forward() }
                .keyboardShortcut("]", modifiers: [.command, .shift])
                .help(text(declaration.nextScene))
                .disabled(!document.canGoForward)
        }
        .labelStyle(.iconOnly)
    }
}

private struct DemoPresenterNotes: View {
    @ObservedObject var document: DemoDocument
    @ObservedObject var session: DemoSession
    private var declaration: Demo { SettingsDeclaration.onboarding.demo }

    var body: some View {
        VStack(spacing: 0) {
            if let tab = document.selectedTab {
                HStack(alignment: .firstTextBaseline, spacing: MacLayout.spacing) {
                    Text(SettingsDeclaration.text(declaration.presenterNotes)).macTextStyle(.headline)
                        .accessibilityAddTraits(.isHeader)
                    Spacer(minLength: MacLayout.spacing)
                    Text(SettingsDeclaration.text(tab.title)).foregroundStyle(supportingInk)
                }
                .padding(.horizontal, MacLayout.windowInset)
                .padding(.bottom, MacLayout.spacing)
                ViewThatFits(in: .vertical) {
                    cue(tab).fixedSize(horizontal: false, vertical: true)
                    ScrollView { cue(tab) }
                }
                .frame(maxHeight: .infinity, alignment: .top)
                .padding(.horizontal, MacLayout.windowInset)
                .padding(.bottom, MacLayout.spacing)
            }
            Divider()
            Button(SettingsDeclaration.text(declaration.replayScene)) {
                Task { await session.replayScene() }
            }
            .disabled(session.externalWorking)
            .frame(maxWidth: .infinity, alignment: .trailing)
            .padding(.horizontal, MacLayout.windowInset)
            .padding(.vertical, MacLayout.spacing)
        }
    }

    private func cue(_ tab: DemoTab) -> some View {
        VStack(alignment: .leading, spacing: MacLayout.spacing) {
            Text(SettingsDeclaration.text(tab.cue)).macTextStyle(.body)
                .fixedSize(horizontal: false, vertical: true)
            Text(SettingsDeclaration.text(session.usesSamples ? declaration.library : declaration.libraryCopy))
                .macTextStyle(.caption)
                .foregroundStyle(supportingInk)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// Identifies the editor and its citation syntax next to the editable text.
private struct DemoDocumentHeader: View {
    let place: WritingPlace
    let scale: CGFloat
    let presenting: Bool
    private var text: (String) -> String { SettingsDeclaration.text }

    var body: some View {
        if let writing = SettingsDeclaration.onboarding.writing.first(where: { $0.id == place }) {
            DemoCardHeader(title: text(writing.title), scale: scale) {
                WritingPlaceMark(place: place)
            } trailing: {
                if let example = writing.example {
                    Text(example).monospaced().foregroundStyle(supportingInk).lineLimit(1)
                } else if !presenting, let line = writing.line {
                    Text(text(line)).foregroundStyle(supportingInk).lineLimit(1)
                }
            }
        }
    }
}

/// A text tab: the code tabs as an editor's plain text, the essay as a page
/// that scrolls its own text.
private struct DemoEditor: View {
    @ObservedObject var document: DemoDocument
    let tab: DemoTab
    let stageTop: CGFloat
    private var scale: CGFloat { document.scale.multiplier }

    var body: some View {
        let editor = VStack(spacing: 0) {
            if let place = tab.place {
                DemoDocumentHeader(place: place, scale: scale, presenting: document.presenting)
                Divider()
            }
            DemoTextView(scroll: document.editor(for: tab), scale: document.scale).id(tab.id)
        }
        if document.presenting {
            GeometryReader { geometry in
                // An essay has room for prose and a bibliography entry at the same zoom.
                let lines = tab.id == .word ? 4 : 1
                let page = (MacLayout.codePreviewHeight + MacLayout.settingsRowHeight * CGFloat(lines)) * scale
                let room = geometry.size.height - stageTop - MacLayout.formInset
                editor
                    .frame(maxWidth: DemoMetrics.pageWidth * scale)
                    .frame(height: max(0, min(page, room)))
                    .modifier(DemoPaper())
                    .padding(.horizontal, MacLayout.formInset)
                    .padding(.top, stageTop)
                    .frame(maxWidth: .infinity)
            }
            .background(DemoBackdrop())
        } else if tab.id == .word {
            editor
                .frame(maxWidth: DemoMetrics.pageWidth * scale)
                .frame(maxHeight: .infinity)
                .modifier(DemoPaper())
                .padding(MacLayout.formInset)
                .frame(maxWidth: .infinity)
                .background(DemoBackdrop())
        } else {
            editor.background(Color(nsColor: .textBackgroundColor))
        }
    }
}

private struct DemoTextView: NSViewRepresentable {
    let scroll: NSScrollView
    let scale: DemoScale
    func makeNSView(context: Context) -> DemoTextViewport { DemoTextViewport(scroll: scroll) }
    func updateNSView(_ view: DemoTextViewport, context: Context) {
        view.magnification = scale.multiplier
        view.needsLayout = true
    }
}

private final class DemoTextViewport: NSView {
    private let scroll: NSScrollView
    var magnification: CGFloat = 1

    init(scroll: NSScrollView) {
        self.scroll = scroll
        super.init(frame: .zero)
        addSubview(scroll)
    }

    required init?(coder: NSCoder) { nil }

    override func layout() {
        super.layout()
        scroll.frame = bounds
        if scroll.magnification != magnification { scroll.magnification = magnification }
        // The clip's zoomed bounds can change while AppKit keeps the old document size.
        let viewport = scroll.contentView.bounds.size
        // A fractional minimum can round up through AppKit's magnification
        // transform, making a document that fits appear to overflow.
        let minimumHeight = viewport.height.rounded(.down)
        guard viewport.width > 0, viewport.height > 0, let text = scroll.documentView as? NSTextView,
              abs(text.frame.width - viewport.width) >= 1 || text.minSize.height != minimumHeight
        else { return }
        text.minSize.height = minimumHeight
        text.setFrameSize(NSSize(width: viewport.width, height: text.frame.height))
        if let layout = text.textLayoutManager {
            layout.ensureLayout(for: layout.documentRange)
            let documentHeight = (layout.usageBoundsForTextContainer.maxY + text.textContainerInset.height * 2).rounded(.up)
            text.setFrameSize(NSSize(width: viewport.width, height: max(minimumHeight, documentHeight)))
        } else {
            text.sizeToFit()
        }
        scroll.reflectScrolledClipView(scroll.contentView)
    }
}

/// A Present mode slide, laid out as a Welcome page: a mark, the feature in
/// a few words, one line on what comes next, and the key that does it.
private struct DemoSlideView: View {
    let slide: DemoSlide
    let declaration: Demo
    let scale: CGFloat
    let shortcut: String?
    let forward: () -> Void
    let back: () -> Void
    let end: () -> Void
    private var text: (String) -> String { SettingsDeclaration.text }

    private var tab: DemoTab? {
        if case let .scene(id) = slide { declaration.tabs.first { $0.id == id } } else { nil }
    }

    private var explainer: DemoExplainer? {
        if case let .explainer(index) = slide, declaration.explainers.indices.contains(index) {
            declaration.explainers[index]
        } else { nil }
    }

    var body: some View {
        VStack(spacing: MacLayout.spacing * scale) {
            Spacer(minLength: 0)
            if explainer == nil {
                mark
                    .frame(height: MacLayout.welcomeHero * scale)
                    .padding(.bottom, MacLayout.spacing * scale)
                    .accessibilityHidden(true)
            }
            Text(title).macTextStyle(.largeTitle)
                .accessibilityAddTraits(.isHeader)
            Text(line).macTextStyle(.title3)
                .foregroundStyle(.white.opacity(0.9))
                .fixedSize(horizontal: false, vertical: true)
            if let explainer {
                diagram(explainer.steps).padding(.top, MacLayout.formInset * scale)
            }
            if tab?.app != nil, let shortcut {
                PickerKeycap(glyph: shortcut).padding(.top, MacLayout.spacing * scale)
            }
            Spacer(minLength: 0)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: DemoMetrics.pageWidth * scale * (explainer == nil ? 1 : 1.5))
        .padding(MacLayout.formInset)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(DemoSlideBackdrop())
        // Slides are the talk, in Ibis's colour; live scenes stay neutral.
        .environment(\.colorScheme, .dark)
        .foregroundStyle(.white)
        // On a slide, as in Keynote: arrows and Space step, Escape ends. Live
        // scenes keep these keys for their text.
        .background {
            Group {
                Button("", action: forward).keyboardShortcut(.rightArrow, modifiers: [])
                Button("", action: forward).keyboardShortcut(.space, modifiers: [])
                Button("", action: back).keyboardShortcut(.leftArrow, modifiers: [])
                Button("", action: end).keyboardShortcut(.cancelAction)
            }
            .opacity(0)
            .accessibilityHidden(true)
        }
    }

    private var title: String {
        switch slide {
        case .intro: text(declaration.introTitle)
        case .explainer: explainer.map { text($0.title) } ?? ""
        case .outro: text(declaration.outroTitle)
        case .scene: tab.map { text($0.slideTitle) } ?? ""
        }
    }

    private var line: String {
        switch slide {
        case .intro: text(declaration.introLine)
        case .explainer: explainer.map { text($0.line) } ?? ""
        case .outro: text(declaration.outroLine)
        case .scene: tab.map { text($0.slideLine) } ?? ""
        }
    }

    /// Boxes joined by arrows, read left to right.
    private func diagram(_ steps: [DemoExplainerStep]) -> some View {
        HStack(alignment: .top, spacing: MacLayout.columnGap * scale) {
            ForEach(Array(steps.enumerated()), id: \.offset) { index, step in
                if index > 0 {
                    DemoSymbol(name: "arrow.forward")
                        .frame(width: MacLayout.iconWidth * scale, height: MacLayout.welcomeHero * scale)
                        .foregroundStyle(.white.opacity(0.7))
                        .accessibilityHidden(true)
                }
                VStack(spacing: MacLayout.spacing * scale) {
                    symbol(step.kind)
                        .frame(width: MacLayout.appIconWidth * scale, height: MacLayout.welcomeHero * scale)
                        .accessibilityHidden(true)
                    Text(text(step.title)).macTextStyle(.title3).fontWeight(.semibold)
                    Text(text(step.line)).macTextStyle(.body)
                        .foregroundStyle(.white.opacity(0.9))
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity)
                .padding(MacLayout.columnGap * scale)
                .background(.white.opacity(0.12), in: .rect(cornerRadius: MacLayout.columnGap * scale))
                .accessibilityElement(children: .combine)
            }
        }
    }

    @ViewBuilder private func symbol(_ kind: DemoExplainerKind) -> some View {
        switch kind {
        case .library: DemoSymbol(name: "books.vertical")
        case .editors: DemoSymbol(name: "doc.text")
        case .aiApp: DemoSymbol(name: "sparkles")
        case .ibis:
            if let bird = DemoSlideBackdrop.bird {
                Image(nsImage: bird).renderingMode(.template).resizable().scaledToFit()
            }
        }
    }

    @ViewBuilder private var mark: some View {
        if let tab, let place = tab.place {
            WritingPlaceMark(place: place, width: MacLayout.welcomeHero * scale)
        } else if let tab {
            DemoSymbol(name: tab.id == .check ? "checkmark.seal" : tab.id == .share ? "shippingbox" : "sparkles")
        } else if let bird = DemoSlideBackdrop.bird {
            Image(nsImage: bird).renderingMode(.template).resizable().scaledToFit()
        }
    }
}

/// A slide's backdrop: Ibis scarlet deepening toward the lower corner, the
/// same in light and dark so white text keeps its contrast.
private struct DemoSlideBackdrop: View {
    /// The bird as a silhouette, to draw in white on the scarlet.
    static let bird = Bundle.main.url(forResource: "ibis-mark-512", withExtension: "png").flatMap(NSImage.init(contentsOf:))

    var body: some View {
        LinearGradient(colors: [Color.ibisScarlet.mix(with: .black, by: 0.2), Color.ibisScarlet.mix(with: .black, by: 0.5)],
                       startPoint: .topLeading, endPoint: .bottomTrailing)
            .ignoresSafeArea()
    }
}

/// A rendered draft, the HTML or the compiled PDF, on the stage in a card of
/// its own. Close, or Escape, returns to the draft.
private struct DemoOutputPreview: View {
    let file: URL
    let scale: CGFloat
    let stageTop: CGFloat
    let close: () -> Void

    var body: some View {
        VStack(spacing: 0) {
            DemoCardHeader(title: file.lastPathComponent, scale: scale) {
                DemoSymbol(name: file.pathExtension == "pdf" ? "doc.richtext" : "safari")
            } trailing: {
                Button(action: close) {
                    Text(PickerWords.text(.shortcutCardClose)).macTextStyle(.callout).fontWeight(.semibold)
                }
                .controlSize(.large)
                .keyboardShortcut(.cancelAction)
            }
            Divider()
            DemoRendered(file: file, scale: scale)
        }
        .modifier(DemoPaper())
        .frame(maxWidth: DemoMetrics.pageWidth * scale)
        .padding(.horizontal, MacLayout.formInset)
        .padding(.top, max(stageTop, MacLayout.formInset))
        .padding(.bottom, MacLayout.formInset)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(DemoBackdrop())
    }
}

/// The rendered page at the stage's zoom: the HTML in WebKit with scripts
/// off, the PDF in PDFKit fitted to the card's width.
private struct DemoRendered: NSViewRepresentable {
    let file: URL
    let scale: CGFloat

    func makeNSView(context: Context) -> NSView {
        if file.pathExtension.lowercased() == "pdf" {
            let view = PDFView()
            view.autoScales = true
            view.displayMode = .singlePageContinuous
            view.backgroundColor = .textBackgroundColor
            view.document = PDFDocument(url: file)
            return view
        }
        let configuration = WKWebViewConfiguration()
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        let view = WKWebView(frame: .zero, configuration: configuration)
        view.pageZoom = scale * 1.25
        view.loadFileURL(file, allowingReadAccessTo: file.deletingLastPathComponent())
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        if let web = view as? WKWebView, web.pageZoom != scale * 1.25 { web.pageZoom = scale * 1.25 }
    }
}

/// The tour: what to try, each step ticking when the picker does it.
private struct DemoTourView: View {
    let declaration: Demo
    @ObservedObject var tour: DemoTour
    let shortcut: String?
    let reset: () -> Void
    private var text: (String) -> String { SettingsDeclaration.text }

    var body: some View {
        let done = declaration.steps.filter { tour.done.contains($0.id) }.count
        Form {
            Section {
                ForEach(declaration.steps, id: \.id) { step in
                    DemoStepRow(step: step, done: tour.done.contains(step.id), hint: text(step.hint),
                                keys: step.keys.flatMap { PickerActionKey($0)?.glyph } ?? shortcut)
                }
            } header: {
                VStack(alignment: .leading, spacing: MacLayout.spacing) {
                    Text(text(declaration.line)).foregroundStyle(supportingInk)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.bottom, MacLayout.tightSpacing)
                    HStack(alignment: .firstTextBaseline) {
                        Text(text(declaration.tourTitle)).macTextStyle(.headline).foregroundStyle(.primary)
                        Spacer()
                        Text(SettingsDeclaration.text(declaration.tourProgress, "\(done)")
                            .replacingOccurrences(of: "{IBIS_COUNT}", with: "\(declaration.steps.count)"))
                            .foregroundStyle(supportingInk)
                    }
                    ProgressView(value: Double(done), total: Double(declaration.steps.count))
                        .controlSize(.small)
                        .accessibilityHidden(true)
                }
                .padding(.bottom, MacLayout.tightSpacing)
            } footer: {
                VStack(alignment: .leading, spacing: MacLayout.spacing) {
                    if done == declaration.steps.count {
                        Text(text(declaration.tourDone)).foregroundStyle(supportingInk)
                    }
                    HStack(spacing: MacLayout.spacing) {
                        Button(text(declaration.reset), action: reset)
                        Text(text(declaration.resetLine)).foregroundStyle(supportingInk)
                    }
                }
            }
        }
        .formStyle(.grouped)
        .scrollContentBackground(.hidden)
        .background(.background.secondary)
    }
}

/// One step: its mark, title and hint, and the key that does it.
private struct DemoStepRow: View {
    let step: DemoStep
    let done: Bool
    let hint: String
    let keys: String?
    @Environment(\.accessibilityReduceMotion) private var reduceMotion

    var body: some View {
        Label {
            VStack(alignment: .leading, spacing: MacLayout.tightSpacing / 2) {
                // The key sits on the title's line, so the hint takes the row's whole width.
                HStack(alignment: .firstTextBaseline) {
                    Text(SettingsDeclaration.text(step.title))
                    Spacer(minLength: MacLayout.spacing)
                    if let keys { PickerKeycap(glyph: keys) }
                }
                Text(hint).foregroundStyle(supportingInk).fixedSize(horizontal: false, vertical: true)
            }
        } icon: {
                Image(systemName: done ? "checkmark.circle.fill" : "circle")
                    .imageScale(.large)
                    .foregroundStyle(done ? Color.accentColor : Color.secondary)
                    .contentTransition(reduceMotion ? .identity : .symbolEffect(.replace))
                    .frame(width: MacLayout.iconWidth)
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(done ? .isSelected : [])
    }
}

/// The AI tab: an invented conversation, labelled as an example, in which an
/// AI app asks Ibis through its MCP tools.
private struct DemoConversation: View {
    @ObservedObject var document: DemoDocument
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    let declaration: Demo
    let stageTop: CGFloat
    private var text: (String) -> String { SettingsDeclaration.text }
    private var shown: Int {
        document.presenting ? max(1, document.exampleTurns) : declaration.conversation.count
    }
    private var width: CGFloat { DemoMetrics.pageWidth * document.scale.multiplier }

    var body: some View {
        let scale = document.scale.multiplier
        VStack(spacing: 0) {
            DemoCardHeader(title: text(declaration.example), scale: scale) {
                DemoSymbol(name: "sparkles")
            } trailing: {
                if document.presenting {
                    Button { document.exampleTurns = shown + 1 } label: {
                        Text(text(declaration.exampleContinue)).macTextStyle(.callout).fontWeight(.semibold)
                    }
                    .controlSize(.large)
                    .buttonStyle(.bordered)
                    // At the end it steps aside, keeping its place, so nothing is left to press.
                    .disabled(shown >= declaration.conversation.count)
                    .opacity(shown >= declaration.conversation.count ? 0 : 1)
                    .accessibilityHidden(shown >= declaration.conversation.count)
                }
            }
            Divider()
            ScrollViewReader { transcript in
                ScrollView {
                    VStack(alignment: .leading, spacing: MacLayout.columnGap) {
                        if !document.presenting {
                            Text(text(declaration.exampleLine)).foregroundStyle(supportingInk)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        ForEach(Array(declaration.conversation.prefix(shown).enumerated()), id: \.offset) { index, turn in
                            DemoTurnView(turn: turn).id(index)
                        }
                    }
                    .padding(MacLayout.windowInset)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .scrollIndicators(document.presenting ? .never : .automatic)
                .onChange(of: document.exampleTurns) { _, count in
                    guard document.presenting, count > 1 else { return }
                    withAnimation(reduceMotion ? nil : .snappy) { transcript.scrollTo(count - 1, anchor: .bottom) }
                }
            }
            .frame(maxHeight: .infinity)
        }
        .modifier(DemoPaper())
        .frame(maxWidth: width)
        .padding(.horizontal, MacLayout.formInset)
        .padding(.top, document.presenting ? stageTop : MacLayout.formInset)
        .padding(.bottom, MacLayout.formInset)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(DemoBackdrop())
    }
}

private struct DemoTurnView: View {
    let turn: DemoTurn

    var body: some View {
        let words = SettingsDeclaration.text(turn.text)
        switch turn.role {
        case .person:
            HStack {
                Spacer(minLength: MacLayout.appIconWidth)
                Text(words)
                    .padding(.horizontal, MacLayout.columnGap)
                    .padding(.vertical, MacLayout.spacing)
                    .background(.fill.tertiary, in: .rect(cornerRadius: MacLayout.columnGap))
            }
        case .tool:
            HStack(alignment: .firstTextBaseline, spacing: MacLayout.spacing) {
                Image(systemName: toolSymbol)
                    .foregroundStyle(supportingInk)
                    .frame(width: MacLayout.iconWidth)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: MacLayout.tightSpacing / 2) {
                    Text(verbatim: "ibis · \(turn.tool ?? "")").macTextStyle(.subheadline, monospaced: true)
                        .fontWeight(.medium)
                    Text(words).foregroundStyle(supportingInk)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.horizontal, MacLayout.columnGap)
            .padding(.vertical, MacLayout.spacing)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.background.secondary, in: .rect(cornerRadius: MacLayout.columnGap))
        case .assistant:
            Text(words).fixedSize(horizontal: false, vertical: true)
        }
    }

    private var toolSymbol: String {
        switch turn.tool {
        case "search": "magnifyingglass"
        case "cite": "quote.opening"
        case "verify": "checkmark.seal"
        default: "gearshape"
        }
    }
}
