import AppKit
import SwiftUI

/// A real check or pack preview driven from the Demo's own profile and
/// manuscript: the draft card, an arrow, and the card of what Ibis made of it.
/// Both cards hold their place before the run, so nothing moves when it ends.
struct DemoSceneView: View {
    @ObservedObject var session: DemoSession
    let tab: DemoTab
    let scale: CGFloat
    let stageTop: CGFloat
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var run = 0
    @State private var running = false
    @State private var failure: String?

    private var report: HomeReport? {
        if case let .report(report)? = session.sceneResults[tab.id]?.result { report } else { nil }
    }

    private var pack: HomePack? {
        if case let .pack(pack)? = session.sceneResults[tab.id]?.result { pack } else { nil }
    }

    /// A check names each citation's works itself; a pack is read beforehand.
    private var citations: [HomeCitation] {
        (tab.id == .check ? report?.citations : nil) ?? session.sceneCitations[tab.id] ?? []
    }

    private var symbol: String { tab.id == .check ? "checkmark.seal" : "shippingbox" }

    var body: some View {
        GeometryReader { geometry in
            let margin = DesignTokens.gapPage
            let gap = DesignTokens.gapPage
            let column = DemoMetrics.tourWidth * scale
            let arrow = MacLayout.iconWidth * scale
            let room = max(0, geometry.size.width - margin * 2)
            let beside = room >= column * 2 + gap * 2 + arrow
            ScrollView {
                if session.document.presenting {
                    DemoStageHeading(tab: tab, scale: scale)
                        .padding(.top, stageTop)
                }
                Group {
                    if beside {
                        HStack(alignment: .top, spacing: gap) {
                            draft.frame(width: column)
                            flow("arrow.forward", size: arrow)
                                .padding(.top, (MacLayout.settingsRowHeight + MacLayout.codePreviewHeight / 2) * scale - arrow / 2)
                            outcome.frame(width: column)
                        }
                    } else {
                        VStack(spacing: gap) {
                            draft
                            flow("arrow.down", size: arrow)
                            outcome
                        }
                        .frame(width: min(room, DemoMetrics.pageWidth * scale))
                    }
                }
                .padding(.horizontal, margin)
                .padding(.top, max(stageTop, margin))
                .padding(.bottom, max(stageTop, margin))
                .frame(maxWidth: .infinity)
            }
            .defaultScrollAnchor(session.document.presenting ? .center : .top, for: .alignment)
        }
        .task { await session.readCitations(tab) }
        .onChange(of: session.sceneResults[tab.id]) { _, job in
            let message: String? = switch job?.result {
            case let .report(report)?: report.message
            case let .pack(pack)?: pack.summary
            default: nil
            }
            if let message {
                NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [
                    .announcement: message, .priority: NSAccessibilityPriorityLevel.medium.rawValue
                ])
            }
        }
        .task(id: run) {
            guard run > 0 else { return }
            running = true
            failure = nil
            defer { running = false }
            do {
                _ = try await session.runScene(tab)
            } catch where !Task.isCancelled {
                failure = PickerWords.text(.requestFailed)
            } catch {}
        }
    }

    private func flow(_ name: String, size: CGFloat) -> some View {
        Image(systemName: name)
            .resizable().scaledToFit()
            .fontWeight(.semibold)
            .frame(width: size, height: size)
            .foregroundStyle(.tertiary)
            .accessibilityHidden(true)
    }

    /// The draft as its file: the citations marked where they sit, and the
    /// scene's button under the text.
    private var draft: some View {
        VStack(spacing: 0) {
            DemoCardHeader(title: tab.manuscript ?? SettingsDeclaration.text(tab.title), scale: scale) {
                WritingPlaceMark(place: .markdown)
            }
            Divider()
            VStack(alignment: .leading, spacing: DesignTokens.gapPage) {
                if let text = session.manuscript(tab) {
                    Text(marked(text)).macTextStyle(.body, monospaced: true)
                        .lineSpacing(DesignTokens.gapTight * scale)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
                if let action = tab.action {
                    Button { run += 1 } label: {
                        Label(SettingsDeclaration.text(action), systemImage: tab.id == .check ? "checkmark.seal" : "square.and.arrow.up")
                            .macTextStyle(.callout).fontWeight(.semibold)
                            // The button keeps its size while it works.
                            .opacity(running ? 0 : 1)
                            .overlay { if running { ProgressView().controlSize(.small) } }
                    }
                    .controlSize(.large)
                    .buttonStyle(.bordered)
                    .disabled(running)
                    .accessibilityLabel(SettingsDeclaration.text(action))
                }
                if let failure { Text(failure).foregroundStyle(supportingInk) }
            }
            .padding(DesignTokens.gapPage)
            .frame(maxWidth: .infinity, alignment: .topLeading)
        }
        .modifier(DemoPaper())
    }

    /// The draft's text with each citation tinted: the accent until a check,
    /// then green for one the library has and orange for one it lacks.
    private func marked(_ text: String) -> AttributedString {
        var marked = AttributedString(text)
        for citation in citations {
            let tint: Color = if tab.id == .check, report != nil {
                (citation.works ?? []).isEmpty ? .orange : .green
            } else {
                .accentColor
            }
            for key in Self.keys(citation) {
                guard let range = marked.range(of: key) else { continue }
                marked[range].backgroundColor = tint.opacity(MacLayout.tintOpacity)
            }
        }
        return marked
    }

    /// The keys a citation names, as the engine writes it: “a; b; c”.
    static func keys(_ citation: HomeCitation) -> [String] {
        citation.text.components(separatedBy: "; ").filter { !$0.isEmpty }
    }

    private var outcome: some View {
        VStack(spacing: 0) {
            DemoCardHeader(title: SettingsDeclaration.text(tab.title), scale: scale) {
                DemoSymbol(name: symbol)
            }
            Divider()
            ZStack(alignment: .topLeading) {
                if let report {
                    result(report).transition(.opacity)
                } else if let pack {
                    VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                        Text(pack.summary).macTextStyle(.title3).fontWeight(.semibold)
                            .accessibilityAddTraits(.isHeader)
                        ForEach(pack.titles.indices, id: \.self) { index in
                            row(pack.titles[index], symbol: "text.book.closed.fill", tint: MacLayout.welcomeInk)
                        }
                        Divider()
                        files(pack.files)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .transition(.opacity)
                } else if let job = session.sceneResults[tab.id] {
                    Text(job.status).foregroundStyle(supportingInk)
                } else {
                    DemoSymbol(name: symbol)
                        .frame(width: MacLayout.appIconWidth * scale, height: MacLayout.appIconWidth * scale)
                        .foregroundStyle(.quaternary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .accessibilityHidden(true)
                }
            }
            .padding(DesignTokens.gapPage)
            .frame(maxWidth: .infinity, minHeight: MacLayout.codePreviewHeight * scale, alignment: .topLeading)
            .animation(reduceMotion ? nil : .easeOut(duration: 0.2), value: report != nil || pack != nil)
        }
        .modifier(DemoPaper())
    }

    private func result(_ report: HomeReport) -> some View {
        let works = citations.flatMap { $0.works ?? [] }
        return VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
            Text(report.message)
                .macTextStyle(.title3).fontWeight(.semibold)
                .fixedSize(horizontal: false, vertical: true)
                .accessibilityAddTraits(.isHeader)
            ForEach(Array(report.findings.enumerated()), id: \.offset) { _, finding in
                row(finding.text, symbol: "exclamationmark.triangle.fill", tint: .orange)
            }
            ForEach(Array(works.enumerated()), id: \.offset) { _, work in
                row(work, symbol: "checkmark.circle.fill", tint: .green)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func row(_ text: String, symbol: String, tint: Color) -> some View {
        Label {
            Text(text).fixedSize(horizontal: false, vertical: true)
        } icon: {
            Image(systemName: symbol).symbolRenderingMode(.hierarchical).foregroundStyle(tint)
        }
    }

    /// The pack's files, each a document with its name, as a folder shows them.
    private func files(_ names: [String]) -> some View {
        let icon = MacLayout.iconWidth * 1.5 * scale
        return LazyVGrid(columns: [GridItem(.adaptive(minimum: icon * 2.25), alignment: .top)],
                         spacing: DesignTokens.gapRelated) {
            ForEach(names, id: \.self) { name in
                VStack(spacing: DesignTokens.gapTight) {
                    DemoSymbol(name: "doc.text.fill")
                        .foregroundStyle(Color.accentColor)
                        .frame(width: icon, height: icon)
                        .accessibilityHidden(true)
                    Text(name).macTextStyle(.callout)
                        .multilineTextAlignment(.center)
                        .lineLimit(2)
                        .fixedSize(horizontal: false, vertical: true)
                }
                .accessibilityElement(children: .combine)
            }
        }
    }
}
