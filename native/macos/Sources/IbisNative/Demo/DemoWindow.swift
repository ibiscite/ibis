import AppKit
import PDFKit
import SwiftUI
import UniformTypeIdentifiers
import WebKit

/// The Ibis Demo window: the pretend document with its tabs, and the tour
/// beside it. The shortcut, or Cite in the toolbar, opens the demo's own
/// picker over it; closing the window ends the demo.
@MainActor
final class DemoWindow: NSWindowController, NSWindowDelegate {
    let session: DemoSession
    private let ended: () -> Void
    private let replace: (DemoWindow, URL?) -> Void
    private(set) var notes: NSPanel?

    init(session: DemoSession, shortcut: @escaping () -> String?,
         replace: @escaping (DemoWindow, URL?) -> Void, ended: @escaping () -> Void) {
        self.session = session
        self.ended = ended
        self.replace = replace
        let window = DemoStageWindow(contentRect: NSRect(origin: .zero, size: DemoMetrics.size),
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
            present: { [weak self] on in self?.present(on) }
        ))
        content.sizingOptions = []
        // SwiftUI owns the title, subtitle and toolbar.
        content.sceneBridgingOptions = [.title, .toolbars]
        window.contentViewController = content
        window.title = SettingsDeclaration.text(SettingsDeclaration.onboarding.demo.title)
        window.toolbarStyle = .unified
        window.collectionBehavior.insert(.fullScreenPrimary)
        window.contentMinSize = DemoMetrics.minimumSize
        window.setContentSize(DemoMetrics.size)
        window.isReleasedWhenClosed = false
        window.delegate = self
        window.center()
        window.presentingKey = { [weak self] event in self?.presentingKey(event) ?? false }
    }

    /// Present fills the screen, so the Dock and menu bar step aside; ending
    /// it, or leaving full screen, ends both.
    func present(_ on: Bool) {
        let document = session.document
        if on { document.startPresenting() } else { document.stopPresenting() }
        guard let window, on != window.styleMask.contains(.fullScreen) else { return }
        changingFullScreen = true
        window.toggleFullScreen(nil)
    }

    /// While the window animates to or from full screen, it keeps its size:
    /// growing it then stretched the stage mid-animation.
    private var changingFullScreen = false

    func windowDidEnterFullScreen(_ notification: Notification) { changingFullScreen = false }
    func windowDidFailToEnterFullScreen(_ window: NSWindow) { changingFullScreen = false }
    func windowDidFailToExitFullScreen(_ window: NSWindow) { changingFullScreen = false }

    func windowDidExitFullScreen(_ notification: Notification) {
        changingFullScreen = false
        if session.document.presenting { session.document.stopPresenting() }
    }

    /// While presenting, the keys a talk uses, as in Keynote and from a
    /// clicker: arrows, Page Up and Down, and Space move; Escape closes a
    /// preview, then ends. Taken before any text view or preview sees them.
    func presentingKey(_ event: NSEvent) -> Bool {
        let document = session.document
        guard document.presenting, !session.pickerIsOpen,
              event.modifierFlags.intersection([.command, .option, .control]).isEmpty else { return false }
        switch event.keyCode {
        case 124, 121, 49: document.forward()
        case 123, 116: document.back()
        case 53:
            if session.preview != nil { session.preview = nil } else { present(false) }
        default: return false
        }
        return true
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
        let size = CGSize(width: DemoMetrics.tourWidth + DesignTokens.gapPage * 2,
                          height: MacLayout.settingsRowHeight * 4)
        let panel = NSPanel(contentRect: CGRect(origin: .zero, size: size),
                            styleMask: [.titled, .closable, .resizable, .utilityWindow, .nonactivatingPanel],
                            backing: .buffered, defer: false)
        // Over the full-screen talk too.
        panel.collectionBehavior.insert(.fullScreenAuxiliary)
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
        guard let window, let area = window.screen?.visibleFrame, !changingFullScreen,
              !window.styleMask.contains(.fullScreen) else { return }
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
    static let pageWidth = MacLayout.settingsFieldWidth * 2 + DesignTokens.gapPage * 2
}

/// The Demo's window, which hears the talk's keys before its contents do.
final class DemoStageWindow: NSWindow {
    var presentingKey: ((NSEvent) -> Bool)?

    override func sendEvent(_ event: NSEvent) {
        if event.type == .keyDown, presentingKey?(event) == true { return }
        super.sendEvent(event)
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
    let present: (Bool) -> Void
    private var declaration: Demo { SettingsDeclaration.onboarding.demo }
    private var text: (String) -> String { SettingsDeclaration.text }

    private var scale: CGFloat { document.scale.multiplier }

    var body: some View {
        GeometryReader { geometry in
            let stageTop = document.presenting ? DesignTokens.gapPage * scale : 0
            HStack(spacing: 0) {
                // One stage for the whole talk: the backdrop stays, and only
                // what stands on it changes from one stop to the next.
                ZStack {
                    if document.presenting, let slide = document.slide {
                        DemoSlideView(slide: slide, declaration: declaration, scale: scale)
                    } else if let tab = document.selectedTab {
                        VStack(spacing: 0) {
                            // Manuscript scenes scroll their heading with the two cards.
                            if document.presenting && tab.manuscript == nil {
                                DemoStageHeading(tab: tab, scale: scale)
                                    .padding(.top, stageTop)
                            }
                            live(tab, stageTop: stageTop)
                        }
                        // Room for the actions and progress under the stage.
                        .padding(.bottom, document.presenting ? MacLayout.settingsRowHeight * 2 * scale : 0)
                    }
                }
                .id(document.stop)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .overlay(alignment: .bottom) {
                    if document.presenting { presentingFooter }
                }
                .overlay {
                    if let file = session.preview {
                        DemoOutputPreview(file: file, scale: scale, stageTop: stageTop) { session.preview = nil }
                    }
                }
                .background(DemoBackdrop())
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
        .onChange(of: document.stop) { session.preview = nil }
        .toolbar {
            // Separate items, so each control keeps its own accessibility label.
            ToolbarItemGroup(placement: .principal) {
                if document.presenting { sceneNavigation }
                scenes
            }
            ToolbarItemGroup(placement: .primaryAction) {
                // While presenting the toolbar stays the same at every stop;
                // a live scene's own actions sit under it, on the stage.
                if !document.presenting, let tab = document.selectedTab, tab.app != nil {
                    Button(text(declaration.cite), action: cite)
                        .help(shortcut().map { "\(text(declaration.cite))  \($0)" } ?? text(declaration.cite))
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
                    present(!document.presenting)
                }
                if !document.presenting { Button(text(declaration.end), action: end) }
            }
        }
    }

    @ViewBuilder private func live(_ tab: DemoTab, stageTop: CGFloat) -> some View {
        if tab.id == .ai {
            DemoConversation(document: document, declaration: declaration, stageTop: stageTop)
        } else if tab.manuscript != nil {
            DemoSceneView(session: session, tab: tab, scale: scale, stageTop: stageTop).id(tab.id)
        } else {
            DemoEditor(document: document, tab: tab, stageTop: stageTop)
        }
    }

    /// Under the stage while presenting: an editor scene's two actions, Cite
    /// with its key and its output, then how far the talk has come.
    private var presentingFooter: some View {
        VStack(spacing: DesignTokens.gapGroup * scale) {
            if document.slide == nil, let tab = document.selectedTab, tab.app != nil {
                HStack(spacing: DesignTokens.gapGroup) {
                    Button(action: cite) {
                        HStack(spacing: DesignTokens.gapRelated) {
                            Text(text(declaration.cite))
                            if let keys = shortcut() { PickerKeycap(glyph: keys) }
                        }
                    }
                    if let action = tab.action {
                        Button {
                            Task { await session.openExternal(tab) }
                        } label: {
                            Text(text(action))
                                .opacity(session.externalWorking ? 0 : 1)
                                .overlay { if session.externalWorking { ProgressView().controlSize(.small) } }
                        }
                        .disabled(session.externalWorking)
                        .accessibilityLabel(text(action))
                    }
                }
                .buttonStyle(.bordered)
                .controlSize(.extraLarge)
                .macTextStyle(.title3).fontWeight(.semibold)
            }
            let progress = document.progress
            let width = DemoMetrics.pageWidth * scale / 3
            Capsule().fill(.quaternary)
                .frame(width: width, height: DesignTokens.gapTight * scale)
                .overlay(alignment: .leading) {
                    Capsule().fill(.secondary)
                        .frame(width: width * CGFloat(progress.index + 1) / CGFloat(progress.count))
                }
                .accessibilityHidden(true)
        }
        .padding(.bottom, DesignTokens.gapPage * scale)
    }

    private var scenes: some View {
        // The menu may write back the scene it shows as the toolbar redraws:
        // only a different scene moves the talk.
        Picker(text(declaration.scene), selection: Binding(get: { document.selected }, set: { tab in
            if tab != document.selected { document.go(.live(tab)) }
        })) {
            ForEach(declaration.tabs, id: \.id) { tab in Text(text(tab.title)).tag(tab.id) }
        }
        .pickerStyle(.menu)
        .labelsHidden()
        .accessibilityLabel(text(declaration.scene))
        .help(text(declaration.scene))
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
                HStack(alignment: .firstTextBaseline, spacing: DesignTokens.gapRelated) {
                    Text(SettingsDeclaration.text(declaration.presenterNotes)).macTextStyle(.headline)
                        .accessibilityAddTraits(.isHeader)
                    Spacer(minLength: DesignTokens.gapRelated)
                    Text(SettingsDeclaration.text(tab.title)).foregroundStyle(supportingInk)
                }
                .padding(.horizontal, DesignTokens.gapPage)
                .padding(.bottom, DesignTokens.gapRelated)
                ViewThatFits(in: .vertical) {
                    cue(tab).fixedSize(horizontal: false, vertical: true)
                    ScrollView { cue(tab) }
                }
                .frame(maxHeight: .infinity, alignment: .top)
                .padding(.horizontal, DesignTokens.gapPage)
                .padding(.bottom, DesignTokens.gapRelated)
            }
            Divider()
            Button(SettingsDeclaration.text(declaration.replayScene)) {
                Task { await session.replayScene() }
            }
            .disabled(session.externalWorking)
            .frame(maxWidth: .infinity, alignment: .trailing)
            .padding(.horizontal, DesignTokens.gapPage)
            .padding(.vertical, DesignTokens.gapRelated)
        }
    }

    private func cue(_ tab: DemoTab) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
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
            // Cap the page so the heading and editor centre together in the stage.
            let lines = tab.id == .word ? 4 : 1
            let page = (MacLayout.codePreviewHeight + MacLayout.settingsRowHeight * CGFloat(lines)) * scale
            editor
                .frame(maxWidth: DemoMetrics.pageWidth * scale, minHeight: 0, maxHeight: page)
                .modifier(DemoPaper())
                .padding(.horizontal, DesignTokens.gapPage)
                .padding(.vertical, stageTop)
                .frame(maxWidth: .infinity)
        } else if tab.id == .word {
            editor
                .frame(maxWidth: DemoMetrics.pageWidth * scale)
                .frame(maxHeight: .infinity)
                .modifier(DemoPaper())
                .padding(DesignTokens.gapPage)
                .frame(maxWidth: .infinity)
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
        // A height whole both before and after zooming: AppKit aligns the
        // zoomed page to whole points, and a fraction would show a scroller
        // on text that fits.
        var lines = (bounds.height / magnification).rounded(.down)
        while lines > 0, (lines * magnification).rounded() != lines * magnification { lines -= 1 }
        let height = lines * magnification
        // On whole points in the window too: a centred card can sit half a point over.
        let frame = convert(CGRect(x: 0, y: bounds.height - height, width: bounds.width, height: height), to: nil)
        scroll.frame = convert(CGRect(origin: CGPoint(x: frame.minX.rounded(.up), y: frame.minY.rounded(.up)),
                                      size: CGSize(width: frame.width.rounded(.down) - 1, height: frame.height)),
                               from: nil)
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
/// A live scene's heading while presenting: what it shows, in a few words,
/// and one line on what to watch for.
struct DemoStageHeading: View {
    let tab: DemoTab
    let scale: CGFloat

    var body: some View {
        VStack(spacing: DesignTokens.gapTight * scale) {
            Text(SettingsDeclaration.text(tab.slideTitle)).macTextStyle(.title).fontWeight(.semibold)
                .accessibilityAddTraits(.isHeader)
            Text(SettingsDeclaration.text(tab.slideLine)).macTextStyle(.title3)
                .foregroundStyle(supportingInk)
                .fixedSize(horizontal: false, vertical: true)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: DemoMetrics.pageWidth * scale)
        .padding(.horizontal, DesignTokens.gapPage)
    }
}

/// A slide, on the same stage as the live scenes: a mark or a few boxes, a
/// title and one line, laid out as a Welcome page.
private struct DemoSlideView: View {
    let slide: DemoSlide
    let declaration: Demo
    let scale: CGFloat
    private var text: (String) -> String { SettingsDeclaration.text }

    private var explainer: DemoExplainer? {
        if case let .explainer(index) = slide, declaration.explainers.indices.contains(index) {
            declaration.explainers[index]
        } else { nil }
    }

    var body: some View {
        VStack(spacing: DesignTokens.gapRelated * scale) {
            Spacer(minLength: 0)
            Text(title).macTextStyle(.largeTitle).fontWeight(.semibold)
                .accessibilityAddTraits(.isHeader)
            Text(line).macTextStyle(.title2)
                .foregroundStyle(supportingInk)
                .fixedSize(horizontal: false, vertical: true)
            if let explainer {
                boxes(explainer).padding(.top, DesignTokens.gapPage * scale)
            }
            Spacer(minLength: 0)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: DemoMetrics.pageWidth * scale * (explainer == nil ? 1 : 1.5))
        .padding(DesignTokens.gapPage)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var title: String {
        switch slide {
        case .intro: text(declaration.introTitle)
        case .outro: text(declaration.outroTitle)
        case .explainer: explainer.map { text($0.title) } ?? ""
        }
    }

    private var line: String {
        switch slide {
        case .intro: text(declaration.introLine)
        case .outro: text(declaration.outroLine)
        case .explainer: explainer.map { text($0.line) } ?? ""
        }
    }

    /// Cards in a row, joined by arrows when they are a flow.
    private func boxes(_ explainer: DemoExplainer) -> some View {
        HStack(alignment: .center, spacing: DesignTokens.gapGroup * scale) {
            ForEach(Array(explainer.steps.enumerated()), id: \.offset) { index, step in
                if index > 0, explainer.joined {
                    DemoSymbol(name: "arrow.forward")
                        .frame(width: MacLayout.iconWidth * scale, height: MacLayout.iconWidth * scale)
                        .foregroundStyle(.tertiary)
                        .accessibilityHidden(true)
                }
                VStack(spacing: DesignTokens.gapRelated * scale) {
                    symbol(step.kind)
                        .frame(width: MacLayout.appIconWidth * scale, height: MacLayout.appIconWidth * scale)
                        .accessibilityHidden(true)
                    Text(text(step.title)).macTextStyle(.title3).fontWeight(.semibold)
                    Text(text(step.line)).macTextStyle(.body)
                        .foregroundStyle(supportingInk)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .top)
                .padding(DesignTokens.gapPage * scale)
                .modifier(DemoPaper())
                .accessibilityElement(children: .combine)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    @ViewBuilder private func symbol(_ kind: DemoExplainerKind) -> some View {
        switch kind {
        case .ibis: MacBrandMark(size: MacLayout.appIconWidth * scale)
        case .library: DemoSymbol(name: "books.vertical").foregroundStyle(MacLayout.welcomeInk)
        case .editors: DemoSymbol(name: "doc.text").foregroundStyle(MacLayout.welcomeInk)
        case .aiApp: DemoSymbol(name: "sparkles").foregroundStyle(MacLayout.welcomeInk)
        case .offline: DemoSymbol(name: "laptopcomputer").foregroundStyle(MacLayout.welcomeInk)
        case .online: DemoSymbol(name: "network").foregroundStyle(MacLayout.welcomeInk)
        case .shortcut: DemoSymbol(name: "keyboard").foregroundStyle(MacLayout.welcomeInk)
        case .pane: DemoSymbol(name: "sidebar.right").foregroundStyle(MacLayout.welcomeInk)
        }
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
        .padding(.horizontal, DesignTokens.gapPage)
        .padding(.top, max(stageTop, DesignTokens.gapPage))
        .padding(.bottom, DesignTokens.gapPage)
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
        view.pageZoom = scale
        // The page as a reader sees it: the system font in a readable column.
        let html = (try? String(contentsOf: file, encoding: .utf8)) ?? ""
        view.loadHTMLString(Self.style + html, baseURL: file.deletingLastPathComponent())
        return view
    }

    func updateNSView(_ view: NSView, context: Context) {
        if let web = view as? WKWebView, web.pageZoom != scale { web.pageZoom = scale }
    }

    private static let style = """
        <style>
        :root { color-scheme: light dark; }
        body { font: 17px/1.55 -apple-system, sans-serif; max-width: 36em; margin: \(2 * DesignTokens.gapSection)px auto; padding: 0 \(DesignTokens.gapPage)px; }
        h1, h2, h3 { line-height: 1.25; }
        a { color: inherit; }
        </style>
        """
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
                VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                    Text(text(declaration.line)).foregroundStyle(supportingInk)
                        .fixedSize(horizontal: false, vertical: true)
                        .padding(.bottom, DesignTokens.gapTight)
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
                .padding(.bottom, DesignTokens.gapTight)
            } footer: {
                VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                    if done == declaration.steps.count {
                        Text(text(declaration.tourDone)).foregroundStyle(supportingInk)
                    }
                    HStack(spacing: DesignTokens.gapRelated) {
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
            VStack(alignment: .leading, spacing: DesignTokens.gapTight / 2) {
                // The key sits on the title's line, so the hint takes the row's whole width.
                HStack(alignment: .firstTextBaseline) {
                    Text(SettingsDeclaration.text(step.title))
                    Spacer(minLength: DesignTokens.gapRelated)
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
                    VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                        if !document.presenting {
                            Text(text(declaration.exampleLine)).foregroundStyle(supportingInk)
                                .fixedSize(horizontal: false, vertical: true)
                        }
                        ForEach(Array(declaration.conversation.prefix(shown).enumerated()), id: \.offset) { index, turn in
                            DemoTurnView(turn: turn).id(index)
                        }
                    }
                    .padding(DesignTokens.gapPage)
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
        .padding(.horizontal, DesignTokens.gapPage)
        .padding(.top, document.presenting ? stageTop : DesignTokens.gapPage)
        .padding(.bottom, DesignTokens.gapPage)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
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
                    .padding(.horizontal, DesignTokens.gapGroup)
                    .padding(.vertical, DesignTokens.gapRelated)
                    .background(.fill.tertiary, in: .rect(cornerRadius: DesignTokens.gapGroup))
            }
        case .tool:
            HStack(alignment: .firstTextBaseline, spacing: DesignTokens.gapRelated) {
                Image(systemName: toolSymbol)
                    .foregroundStyle(supportingInk)
                    .frame(width: MacLayout.iconWidth)
                    .accessibilityHidden(true)
                VStack(alignment: .leading, spacing: DesignTokens.gapTight / 2) {
                    Text(verbatim: "ibis · \(turn.tool ?? "")").macTextStyle(.subheadline, monospaced: true)
                        .fontWeight(.medium)
                    Text(words).foregroundStyle(supportingInk)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            .padding(.horizontal, DesignTokens.gapGroup)
            .padding(.vertical, DesignTokens.gapRelated)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(.background.secondary, in: .rect(cornerRadius: DesignTokens.gapGroup))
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
