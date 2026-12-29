import CIbisNative
import SwiftUI
import UniformTypeIdentifiers

/// One opened Share sheet: what is shared, what was chosen, and the engine's last answer.
struct HomeSharing: Identifiable {
    let id = UUID()
    let source: HomePackSource
    var way: HomeShareAs?
    var style: SettingsCatalogueOption?
    var format: HomeExportFormat?
    var folder = false
    var numbered = false
    var pdfs = false
    var referenceFiles = false
    fileprivate(set) var share: HomeShare?
    /// The answer is about what is chosen now. Nothing goes out before that.
    fileprivate(set) var current = false
    /// Something else was chosen while this was prepared: it is asked when that job ends.
    fileprivate(set) var again = false
    fileprivate(set) var problem: String?
    /// What was sent, once. Its confirmation is spent.
    fileprivate(set) var sent: HomeSendOffer?
    fileprivate(set) var sendReport: HomeReport?

    /// Sending cannot be stopped, so its sheet stays to say how it ended.
    var sending = false
    var ready: HomeShareHandoff? { current ? share?.handoff : nil }
    /// What is chosen now has no answer: the last preview would be about something else.
    var refused: String? { current ? nil : problem }

    fileprivate var choice: HomeShareChoice {
        HomeShareChoice(folder: folder, format: format, numbered: numbered, pdfs: pdfs,
                        referenceFiles: referenceFiles, style: style?.id, way: way)
    }

    /// A row the answer has no use for keeps what was chosen there before.
    fileprivate mutating func fill(_ answer: HomeShare, styles: [SettingsCatalogueOption]) {
        share = answer
        current = true
        problem = nil
        way = answer.choice.way
        format = answer.choice.format ?? format
        if let id = answer.choice.style, id != style?.id {
            style = styles.first { $0.id == id } ?? SettingsCatalogueOption(id: id, label: id)
        }
    }
}

extension HomeStore {
    func shareShown() {
        guard !busy else { return }
        switch section {
        case .thisDocument:
            if let source = reports[.thisDocument]?.tools?.pack { beginShare(source) }
        case .library:
            guard !libraryLoading, libraryReadError == nil, let library, acceptsList(selectedItems) else { return }
            // The whole list, with the rows that are not loaded yet.
            beginShare(chosen.isEmpty ? .shown(query: library.query) : .selection(items: selectedItems))
        }
    }

    func beginShare(_ source: HomePackSource) {
        guard model != nil, !busy else { return }
        var next = HomeSharing(source: source)
        next.style = style
        sharing = next
        prepareShare()
    }

    /// Every choice asks again, and stops the one still being prepared.
    func chooseShare(_ change: (inout HomeSharing) -> Void) {
        guard var next = sharing, !next.sending else { return }
        change(&next)
        guard next.choice != sharing?.choice else { return }
        next.current = false
        next.problem = nil
        // What was sent was another file.
        next.sent = nil
        next.sendReport = nil
        next.again = busy
        sharing = next
        if busy { cancel() } else { prepareShare() }
    }

    func prepareShare() {
        sharing?.again = false
        guard let sharing else { return }
        run(.prepareShare(choice: sharing.choice, source: sharing.source))
    }

    func acknowledgeShare() {
        guard !busy, let revision = sharing?.share?.acknowledge else { return }
        sharing?.current = false
        run(.acknowledgeShare(revision: revision))
    }

    /// A share job ended. An answer to an earlier choice, or for a sheet that was closed, is not shown.
    func shareEnded(_ result: Result<HomeShare, SharingProblem>) {
        guard sharing?.again == false else { return }
        switch result {
        case let .success(share): self.sharing?.fill(share, styles: model?.styles ?? [])
        case let .failure(problem): self.sharing?.problem = problem.text
        }
    }

    struct SharingProblem: Error { let text: String }

    func copyShare() {
        guard sharing?.sending == false, let handoff = sharing?.ready, let text = handoff.text, let words = model?.share.words else { return }
        guard write(text, html: handoff.html, rtf: handoff.rtf, token: ibis_native_begin(false)) else {
            sharing?.problem = PickerWords.text(.requestFailed)
            return
        }
        sharing = nil
        NoticeHUD.shared.show(words.copied, kind: .copy)
    }

    /// With a destination the engine checks and saves in one request. Native handoffs only ask it to check.
    private func checkShareFile(_ file: HomeShareFile, sheet: UUID, destination: String? = nil, replace: Bool = false) async -> Bool {
        func current() -> Bool {
            !Task.isCancelled && sharing?.id == sheet && sharing?.ready?.files.contains(file) == true
        }
        guard current() else { return false }
        let problem: String?
        do {
            problem = try await engine.requestHomeSaveShare(.init(
                destination: destination, language: PickerWords.language,
                libraryFile: libraryFile?.path, path: file.path, replace: replace)).problem
        } catch { problem = error.localizedDescription }
        guard current() else { return false }
        if let problem {
            sharing?.problem = problem
            return false
        }
        return true
    }

    func saveShare() {
        guard let sheet = sharing?.id, let files = sharing?.ready?.files, let first = files.first, let window else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = first.filename
        let types = files.map { UTType(filenameExtension: ($0.filename as NSString).pathExtension) }
        if let known = types as? [UTType], known.allSatisfy(\.isDeclared) {
            panel.allowedContentTypes = known
            panel.showsContentTypes = known.count > 1
        }
        panel.beginSheetModal(for: window.attachedSheet ?? window) { [weak self] response in
            guard let self, response == .OK, let destination = panel.url else { return }
            let kind = destination.pathExtension.lowercased()
            let file = files.first { ($0.filename as NSString).pathExtension == kind }
                ?? zip(files, types).first { $0.1 != nil && $0.1 == panel.currentContentType }?.0
                ?? (files.count == 1 ? first : nil)
            // Never another format under the name that was typed.
            guard let file else { return shareFailed(sheet) }
            // The panel asked before it replaced a file. One that appears later was never asked about.
            let replace = FileManager.default.fileExists(atPath: destination.path)
            let source = URL(fileURLWithPath: file.path)
            Task {
                do {
                    if try source.resourceValues(forKeys: [.isRegularFileKey]).isRegularFile == true {
                        guard await self.checkShareFile(file, sheet: sheet, destination: destination.path, replace: replace) else { return }
                    } else {
                        // A pack that is a folder never replaces anything.
                        guard await self.checkShareFile(file, sheet: sheet) else { return }
                        try FileManager.default.copyItem(at: source, to: destination)
                    }
                    guard self.sharing?.id == sheet, self.sharing?.sending == false else { return }
                    self.sharing = nil
                    self.reveal(destination.path)
                } catch where self.sharing?.id == sheet {
                    self.sharing?.problem = error.localizedDescription
                } catch {}
            }
        }
    }

    /// A copy in the cloud folder, whose own share menu makes the link.
    func shareLink(in cloud: HomeCloudFolder, onSaved: ((URL) -> Void)? = nil) async {
        guard let sheet = sharing?.id, let file = sharing?.ready?.files.first,
              await checkShareFile(file, sheet: sheet) else { return }
        let files = FileManager.default
        let folder = URL(fileURLWithPath: cloud.path, isDirectory: true).appendingPathComponent("Ibis Packs", isDirectory: true)
        do {
            // The cloud folder itself is never made here: without it, the service is gone.
            guard try URL(fileURLWithPath: cloud.path).resourceValues(forKeys: [.isDirectoryKey]).isDirectory == true else {
                throw CocoaError(.fileNoSuchFile)
            }
            try files.createDirectory(at: folder, withIntermediateDirectories: true)
            let filename = file.filename as NSString
            let ext = filename.pathExtension.isEmpty ? "" : "." + filename.pathExtension
            let taken = Set(try files.contentsOfDirectory(atPath: folder.path).map { $0.lowercased() })
            var name = file.filename
            var suffix = 2
            while taken.contains(name.lowercased()) {
                name = "\(filename.deletingPathExtension) \(suffix)\(ext)"
                suffix += 1
            }
            let destination = folder.appendingPathComponent(name)
            try files.copyItem(at: URL(fileURLWithPath: file.path), to: destination)
            if let onSaved { onSaved(destination) }
            else if let window, let view = (window.attachedSheet ?? window).contentView {
                fileSharing.show([destination], relativeTo: view.bounds, of: view) { [weak self] in self?.shareFailed(sheet) }
            }
        } catch { shareFailed(sheet) }
    }

    /// The system's share menu gets the preview's own rendering: formatted text, web addresses or the file.
    static func shareItems(_ handoff: HomeShareHandoff, as way: HomeShareAs?) -> [Any] {
        // Text too long to hand over at once goes as its file.
        guard handoff.text != nil else { return handoff.files.first.map { [URL(fileURLWithPath: $0.path)] } ?? [] }
        switch way {
        case .links: return handoff.text?.split(separator: "\n").compactMap { URL(string: String($0)) } ?? []
        case .bibliography, .citation, nil:
            let rich = handoff.rtf.flatMap { NSAttributedString(rtf: Data($0.utf8), documentAttributes: nil) }
            return [rich ?? NSAttributedString(string: handoff.text ?? "")]
        case .referenceFile, .pack: return handoff.files.first.map { [URL(fileURLWithPath: $0.path)] } ?? []
        }
    }

    func shareItems(sheet: UUID) async -> [Any] {
        guard let sharing, sharing.id == sheet, let handoff = sharing.ready else { return [] }
        let items = Self.shareItems(handoff, as: sharing.way)
        if (items.first as? URL)?.isFileURL == true {
            guard let file = handoff.files.first, await checkShareFile(file, sheet: sheet) else { return [] }
        }
        return items
    }

    func shareFileDrag(_ file: HomeShareFile, sheet: UUID) -> NSItemProvider {
        guard let sharing, sharing.id == sheet, sharing.ready?.files.first == file else { return NSItemProvider() }
        let url = URL(fileURLWithPath: file.path)

        // A recipient can ask for the file or its URL long after the drag begins. Check each request.
        let provider = NSItemProvider()
        provider.suggestedName = file.filename
        let type: UTType = sharing.way == .pack
            ? (sharing.folder ? .folder : .zip)
            : (UTType(filenameExtension: url.pathExtension) ?? .data)
        provider.registerFileRepresentation(forTypeIdentifier: type.identifier, fileOptions: [], visibility: .all) { completion in
            Task { @MainActor in
                if await self.checkShareFile(file, sheet: sheet) { completion(url, false, nil) }
                else { completion(nil, false, CocoaError(.userCancelled)) }
            }
            return nil
        }
        provider.registerDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier, visibility: .all) { completion in
            Task { @MainActor in
                if await self.checkShareFile(file, sheet: sheet) { completion(url.dataRepresentation, nil) }
                else { completion(nil, CocoaError(.userCancelled)) }
            }
            return nil
        }
        return provider
    }

    /// One confirmation is sent once. The file stays for Save As and Share.
    func send(_ offer: HomeSendOffer) {
        guard !busy, let sharing, sharing.sent == nil, let confirmation = offer.confirmation,
              sharing.ready?.sends.contains(offer) == true else { return }
        self.sharing?.sent = offer
        self.sharing?.sending = true
        run(.send(confirmation: confirmation))
    }

    func shareFailed(_ sheet: UUID?) {
        guard let sheet, sharing?.id == sheet else { return }
        sharing?.problem = PickerWords.text(.requestFailed)
    }

    func sendEnded(_ report: HomeReport?, problem: String? = nil) {
        sharing?.sending = false
        sharing?.sendReport = report
        sharing?.problem = report == nil ? problem ?? sharing?.sent?.unknown : nil
    }
}

/// Share, from the toolbar or the picker: what, as what, how it will look, and one main button.
struct HomeShareSheet: View {
    @ObservedObject var store: HomeStore
    let model: HomeModel
    @State private var slow = false

    private var words: HomeShareWords { model.share.words }

    var body: some View {
        if let sharing = store.sharing {
            VStack(spacing: 0) {
                if let share = sharing.share {
                    Form {
                        options(sharing, share).disabled(sharing.sending)
                        preview(sharing, share)
                        offers(sharing)
                    }
                    .formStyle(.grouped)
                    .scrollBounceBehavior(.basedOnSize)
                    notes(sharing, share)
                } else if let problem = sharing.problem {
                    ContentUnavailableView(problem, systemImage: "square.and.arrow.up")
                } else {
                    ProgressView().controlSize(.small).opacity(slow ? 1 : 0)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
                Divider()
                footer(sharing)
            }
            // One size for every choice, so the main button never moves.
            .frame(width: MacLayout.shareSize.width, height: MacLayout.shareSize.height)
            .interactiveDismissDisabled(sharing.sending)
            .task(id: sharing.current || sharing.problem != nil) {
                slow = false
                guard !sharing.current, sharing.problem == nil else { return }
                try? await Task.sleep(for: .milliseconds(400))
                slow = !Task.isCancelled
            }
        }
    }

    private func choice<Value>(_ path: WritableKeyPath<HomeSharing, Value>, _ sharing: HomeSharing) -> Binding<Value> {
        Binding { store.sharing?[keyPath: path] ?? sharing[keyPath: path] }
            set: { value in store.chooseShare { $0[keyPath: path] = value } }
    }

    private func options(_ sharing: HomeSharing, _ share: HomeShare) -> some View {
        Section {
            Picker(words.asLabel, selection: choice(\.way, sharing)) {
                ForEach(share.ways, id: \.way) { Text($0.label).tag(Optional($0.way)) }
            }
            if share.hasStyle, sharing.refused == nil {
                CitationFormatChoice(label: words.style, prompt: model.words.searchStyles, defaultLabel: nil,
                                     selection: choice(\.style, sharing), search: store.citationStyles)
            }
            if !share.formats.isEmpty, sharing.refused == nil {
                Picker(words.fileFormat, selection: choice(\.format, sharing)) {
                    ForEach(share.formats, id: \.format) { Text($0.label).tag(Optional($0.format)) }
                }
            }
            if share.choice.way == .pack {
                // Two rows, so the preview stays in view.
                Grid(alignment: .leading, horizontalSpacing: DesignTokens.gapPage, verticalSpacing: DesignTokens.gapRelated) {
                    GridRow {
                        Toggle(words.pdfs, isOn: choice(\.pdfs, sharing))
                        Toggle(words.referenceFiles, isOn: choice(\.referenceFiles, sharing))
                    }
                    GridRow {
                        Toggle(words.numbered, isOn: choice(\.numbered, sharing))
                        Toggle(words.folder, isOn: choice(\.folder, sharing))
                    }
                }
                .toggleStyle(.checkbox)
            }
        } header: {
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(words.title).macTextStyle(.headline).accessibilityAddTraits(.isHeader)
                Text(share.scope).fontWeight(.regular).foregroundStyle(supportingInk)
            }
        }
    }

    @ViewBuilder
    private func preview(_ sharing: HomeSharing, _ share: HomeShare) -> some View {
        if let refused = sharing.refused {
            Section { Label(refused, systemImage: "exclamationmark.triangle") }
        } else {
            rendering(sharing, share)
        }
    }

    private func rendering(_ sharing: HomeSharing, _ share: HomeShare) -> some View {
        Section {
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                ForEach(Array(SharePreview.lines(share).enumerated()), id: \.offset) { _, line in
                    Text(line).fixedSize(horizontal: false, vertical: true)
                }
                if let more = share.more { Text(more).foregroundStyle(supportingInk) }
            }
            .monospaced(share.choice.way == .referenceFile)
            // Copying from the preview is handing it over too.
            .modifier(Selectable(on: sharing.ready != nil))
            .frame(maxWidth: .infinity, alignment: .leading)
            .opacity(slow ? 0.5 : 1)
            if let detail = share.detail {
                LabeledContent {
                    HStack(spacing: DesignTokens.gapRelated) {
                        if !clouds(share).isEmpty {
                            Menu(model.words.shareLink) {
                                ForEach(clouds(share), id: \.path) { folder in
                                    Button(folder.name) {
                                        Task {
                                            guard store.sharing?.id == sharing.id else { return }
                                            await store.shareLink(in: folder)
                                        }
                                    }
                                }
                            }
                            .menuStyle(.borderlessButton)
                            .fixedSize()
                            .disabled(sharing.ready == nil || sharing.sending)
                        }
                        if let file = sharing.ready?.files.first {
                            ShareFile(url: URL(fileURLWithPath: file.path)) {
                                store.shareFileDrag(file, sheet: sharing.id)
                            }
                        }
                    }
                } label: {
                    Text(detail).foregroundStyle(supportingInk)
                }
            }
        } footer: {
            // What stays behind after a yes.
            if share.acknowledge == nil, !share.exclusions.isEmpty {
                Text(share.exclusions.joined(separator: "\n")).foregroundStyle(supportingInk)
            }
            // Who can open it is said before the choice.
            if !clouds(share).isEmpty { Text(model.words.shareLinkHelp).foregroundStyle(supportingInk) }
        }
    }

    private func clouds(_ share: HomeShare) -> [HomeCloudFolder] {
        share.choice.way == .pack ? store.model?.cloudFolders ?? [] : []
    }

    @ViewBuilder
    private func offers(_ sharing: HomeSharing) -> some View {
        if let offers = sharing.ready?.sends, !offers.isEmpty {
            Section {
                ForEach(offers, id: \.self) { offer in
                    DisclosureGroup(offer.destination) {
                        Text(offer.review).textSelection(.enabled)
                        if offer.confirmation != nil, sharing.sent == nil {
                            Button(offer.label) { store.send(offer) }.disabled(store.busy)
                        }
                    }
                }
            }
        }
        if let report = sharing.sendReport {
            Section {
                Text(report.message).textSelection(.enabled)
                if let link = report.link, let url = URL(string: link), url.scheme == "https" {
                    Link(model.words.openSent, destination: url)
                }
            }
        }
    }

    /// Above the buttons, so what holds them back is always in view.
    @ViewBuilder
    private func notes(_ sharing: HomeSharing, _ share: HomeShare) -> some View {
        let held = share.acknowledge == nil || sharing.refused != nil ? [] : share.exclusions
        if let problem = sharing.problem, sharing.current {
            Label(problem, systemImage: "exclamationmark.triangle")
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, DesignTokens.gapSection)
                .padding(.bottom, DesignTokens.gapRelated)
        } else if !held.isEmpty {
            ScrollView {
                Label(held.joined(separator: "\n"), systemImage: "exclamationmark.triangle")
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .scrollBounceBehavior(.basedOnSize)
            .frame(maxHeight: MacLayout.shareNotes)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, DesignTokens.gapSection)
            .padding(.bottom, DesignTokens.gapRelated)
        }
    }

    private func footer(_ sharing: HomeSharing) -> some View {
        let share = sharing.share
        let saves = share?.main == .save
        // While something waits for a yes, that is the only question.
        let asks = share?.acknowledge != nil && sharing.refused == nil
        return HStack(spacing: DesignTokens.gapRelated) {
            if share != nil, !asks {
                HomeShareButton(label: words.share) { [weak store, id = sharing.id] in
                    await store?.shareItems(sheet: id) ?? []
                } failed: { [weak store, id = sharing.id] in
                    store?.shareFailed(id)
                }
                .fixedSize()
                .disabled(sharing.ready == nil)
                if !saves {
                    Button(words.saveAs, action: store.saveShare).disabled(sharing.ready == nil)
                } else if share?.canCopy == true {
                    Button(words.copy, action: store.copyShare).disabled(sharing.ready == nil)
                }
            }
            if slow || sharing.sending { ProgressView().controlSize(.small) }
            Spacer()
            Button(words.cancel) { store.sharing = nil }
                .keyboardShortcut(.cancelAction)
                .disabled(sharing.sending)
            if asks {
                // Return must not agree to something that was not read.
                Button(words.continueWithout, action: store.acknowledgeShare)
                    .buttonStyle(.borderedProminent)
                    .disabled(!sharing.current)
            } else {
                Button(saves ? words.saveAs : words.copy, action: saves ? store.saveShare : store.copyShare)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(sharing.ready == nil || sharing.sending)
            }
        }
        .padding(DesignTokens.gapSection)
    }
}

/// The preview's lines, with the italics and bold the copied text carries.
enum SharePreview {
    /// Beyond this, reading the rich text would hold up the sheet.
    private static let richest = 200_000

    @MainActor
    static func lines(_ share: HomeShare) -> [AttributedString] {
        let rich = share.handoff?.rtf.flatMap { rtf in
            rtf.utf8.count > richest ? nil : NSAttributedString(rtf: Data(rtf.utf8), documentAttributes: nil)
        }
        return share.preview.map { line in
            let line = line.trimmingCharacters(in: .newlines)
            var shown = AttributedString(line)
            guard let rich, let range = rich.string.range(of: line) else { return shown }
            let place = NSRange(range, in: rich.string)
            rich.enumerateAttribute(.font, in: place) { font, run, _ in
                guard let traits = (font as? NSFont)?.fontDescriptor.symbolicTraits else { return }
                var intent = InlinePresentationIntent()
                if traits.contains(.italic) { intent.insert(.emphasized) }
                if traits.contains(.bold) { intent.insert(.stronglyEmphasized) }
                let local = NSRange(location: run.location - place.location, length: run.length)
                if !intent.isEmpty, let text = Range(local, in: line), let part = Range(text, in: shown) {
                    shown[part].inlinePresentationIntent = intent
                }
            }
            return shown
        }
    }
}

private struct Selectable: ViewModifier {
    let on: Bool

    func body(content: Content) -> some View {
        if on { content.textSelection(.enabled) } else { content.textSelection(.disabled) }
    }
}

/// The file as Finder draws it: drag it into Mail, Messages or a folder.
private struct ShareFile: View {
    let url: URL
    let drag: () -> NSItemProvider

    var body: some View {
        Image(nsImage: NSWorkspace.shared.icon(forFile: url.path))
            .resizable()
            .frame(width: MacLayout.iconWidth, height: MacLayout.iconWidth)
            .help(url.lastPathComponent)
            .onDrag(drag)
            .accessibilityLabel(url.lastPathComponent)
    }
}

/// The system's share menu needs a view to open from.
private struct HomeShareButton: NSViewRepresentable {
    let label: String
    let items: @MainActor () async -> [Any]
    let failed: () -> Void
    @Environment(\.isEnabled) private var enabled

    func makeCoordinator() -> Coordinator { Coordinator() }

    func makeNSView(context: Context) -> NSButton {
        let button = NSButton(title: label, target: context.coordinator, action: #selector(Coordinator.show(_:)))
        button.image = NSImage(systemSymbolName: "square.and.arrow.up", accessibilityDescription: nil)
        button.imagePosition = .imageLeading
        button.bezelStyle = .rounded
        return button
    }

    func updateNSView(_ button: NSButton, context: Context) {
        button.title = label
        button.isEnabled = enabled
        context.coordinator.items = items
        context.coordinator.failed = failed
    }

    @MainActor final class Coordinator: NSObject {
        var items: @MainActor () async -> [Any] = { [] }
        var failed: () -> Void = {}
        private let picker = FileSharingPicker()

        @objc func show(_ sender: NSButton) {
            Task { [items, failed] in
                let ready = await items()
                guard !ready.isEmpty, sender.window != nil else { return }
                picker.show(ready, relativeTo: sender.bounds, of: sender, onFailure: failed)
            }
        }
    }
}
