import CIbisNative
import SwiftUI
import UniformTypeIdentifiers

extension HomeStore {
    /// Saving and native handoffs both recheck the review on its own connection.
    func checkShareFile(_ file: HomeShareFile, revision: UInt64, destination: URL? = nil,
                        replace: Bool = false, folder: URL? = nil) async throws -> URL {
        guard card?.revision == revision, !Task.isCancelled else { throw LinkError.changed }
        let result = try await engine.requestHomeSaveShare(.init(
            destination: destination?.path, folder: folder?.path, language: PickerWords.language,
            libraryFile: libraryFile?.path, path: file.path, replace: replace))
        guard card?.revision == revision, !Task.isCancelled else { throw LinkError.changed }
        if let problem = result.problem { throw ShareProblem(errorDescription: problem) }
        if let folder {
            guard let name = result.filename else { throw LinkError.invalidFrame }
            return folder.appendingPathComponent(name)
        }
        return destination ?? URL(fileURLWithPath: file.path)
    }

    private struct ShareProblem: LocalizedError { let errorDescription: String? }

    /// A cancelled panel or system chooser leaves the card in place.
    func deliver(_ action: CardDelivery, _ payload: HomeShareHandoff, title: String,
                 label: String, revision: UInt64) async throws -> Bool {
        switch action {
        case .copy:
            guard let text = payload.text, write(text, html: payload.html, rtf: payload.rtf, token: ibis_native_begin(false))
            else { throw LinkError.changed }
            if model != nil { NoticeHUD.shared.show(SettingsDeclaration.text("picker-copied"), kind: .copy) }
            return true
        case .save, .saveFolder:
            guard let window, let first = payload.files.first else { throw LinkError.changed }
            let panel: NSSavePanel = action == .saveFolder ? NSOpenPanel() : NSSavePanel()
            let confirmation = SaveConfirmation()
            panel.title = title
            panel.prompt = label
            if let open = panel as? NSOpenPanel {
                open.canChooseFiles = false
                open.canChooseDirectories = true
                open.canCreateDirectories = true
            } else {
                panel.delegate = confirmation
                panel.nameFieldStringValue = first.filename
                let types = payload.files.compactMap { UTType(filenameExtension: ($0.filename as NSString).pathExtension) }
                if types.count == payload.files.count, types.allSatisfy(\.isDeclared) {
                    panel.allowedContentTypes = types
                    panel.showsContentTypes = types.count > 1
                }
            }
            guard await panel.beginSheetModal(for: window.attachedSheet ?? window) == .OK,
                  let destination = panel.url else { return false }
            let saved: URL
            if action == .saveFolder {
                saved = try await checkShareFile(first, revision: revision, folder: destination)
            } else {
                guard let file = payload.files.first(where: {
                    ($0.filename as NSString).pathExtension.lowercased() == destination.pathExtension.lowercased()
                }) else { throw LinkError.changed }
                saved = try await checkShareFile(file, revision: revision, destination: destination,
                                                 replace: confirmation.confirmed(destination))
            }
            NoticeHUD.shared.show(saved.lastPathComponent)
            reveal(saved.path)
            return true
        case .shareText:
            guard let text = payload.text else { throw LinkError.invalidFrame }
            let items: [Any]
            if card?.rows.contains(where: { $0.preview?.urls == true }) == true {
                items = text.split(separator: "\n").compactMap { URL(string: String($0)) }
            } else {
                let rich = payload.rtf.flatMap { NSAttributedString(rtf: Data($0.utf8), documentAttributes: nil) }
                items = [rich ?? NSAttributedString(string: text)]
            }
            try showSharing(items, revision: revision)
        case .shareFiles, .shareFolder:
            var urls: [URL] = []
            for file in payload.files { urls.append(try await checkShareFile(file, revision: revision)) }
            try showSharing(urls, revision: revision)
        }
        return false
    }

    private func showSharing(_ items: [Any], revision: UInt64) throws {
        guard let window, let view = (window.attachedSheet ?? window).contentView, !items.isEmpty else {
            throw LinkError.changed
        }
        fileSharing.show(items, relativeTo: view.bounds, of: view) { [weak self] in
            self?.cardProblem(PickerWords.text(.requestFailed), revision: revision)
        }
    }

    /// Drag, Open With and cloud folders request the file by pressing the card's Save button.
    func reviewedFile(_ preview: CardPreview, revision: UInt64) async throws -> HomeShareFile {
        guard !busy, card?.revision == revision, let role = preview.save else { throw LinkError.changed }
        let work = HomeWork.card(act: .press(button: role, file: nil), revision: revision, typed: [])
        let response = try await engine.sendChange(HomeStartMethod.self, .init(
            language: PickerWords.language, libraryFile: libraryFile?.path, work: work))
        guard card?.revision == revision, case let .delivery(action, payload, _) = response.result,
              action == .save || action == .saveFolder, let file = payload.files.first,
              file.filename == preview.filename else { throw LinkError.changed }
        return file
    }

    func shareLink(_ preview: CardPreview, in cloud: HomeCloudFolder, revision: UInt64) async throws -> URL {
        let file = try await reviewedFile(preview, revision: revision)
        let folder = URL(fileURLWithPath: cloud.path, isDirectory: true).appendingPathComponent(SettingsDeclaration.text("home-packs-folder"), isDirectory: true)
        let manager = FileManager.default
        if !manager.fileExists(atPath: folder.path) {
            try manager.createDirectory(at: folder, withIntermediateDirectories: false)
        }
        let values = try folder.resourceValues(forKeys: [.isDirectoryKey, .isSymbolicLinkKey])
        guard values.isDirectory == true, values.isSymbolicLink != true else { throw LinkError.changed }
        return try await checkShareFile(file, revision: revision, folder: folder)
    }

    func shareFileDrag(_ preview: CardPreview, revision: UInt64) -> NSItemProvider {
        let provider = NSItemProvider()
        guard let name = preview.filename, card?.revision == revision else { return provider }
        provider.suggestedName = name
        let type = preview.folder ? UTType.folder : UTType(filenameExtension: (name as NSString).pathExtension) ?? .data
        let file = Task { try await reviewedFile(preview, revision: revision) }
        // The recipient can request either representation much later. Validate each one.
        let checked: @MainActor () async throws -> URL = {
            do { return try await self.checkShareFile(file.value, revision: revision) }
            catch { self.cardProblem(error.localizedDescription, revision: revision); throw error }
        }
        provider.registerFileRepresentation(forTypeIdentifier: type.identifier, fileOptions: [], visibility: .all) { done in
            Task { @MainActor in
                do { done(try await checked(), false, nil) } catch { done(nil, false, error) }
            }
            return nil
        }
        provider.registerDataRepresentation(forTypeIdentifier: UTType.fileURL.identifier, visibility: .all) { done in
            Task { @MainActor in
                do { done(try await checked().dataRepresentation, nil) } catch { done(nil, error) }
            }
            return nil
        }
        return provider
    }

    func shareInCloud(_ preview: CardPreview, in folder: HomeCloudFolder, revision: UInt64) async {
        do {
            let url = try await shareLink(preview, in: folder, revision: revision)
            NoticeHUD.shared.show(url.lastPathComponent)
            try showSharing([url], revision: revision)
        } catch { cardProblem(error.localizedDescription, revision: revision) }
    }

    func openWith(_ preview: CardPreview, application: URL, revision: UInt64) async {
        do {
            let file = try await reviewedFile(preview, revision: revision)
            let url = try await checkShareFile(file, revision: revision)
            _ = try await NSWorkspace.shared.open([url], withApplicationAt: application, configuration: .init())
        } catch { cardProblem(error.localizedDescription, revision: revision) }
    }
}

struct CardFileActions: View {
    @ObservedObject var store: HomeStore
    let preview: CardPreview
    let revision: UInt64

    var body: some View {
        if let name = preview.filename, let model = store.model {
            let type = preview.folder ? UTType.folder : UTType(filenameExtension: (name as NSString).pathExtension) ?? .data
            HStack {
                Image(nsImage: NSWorkspace.shared.icon(for: type)).resizable()
                    .frame(width: MacLayout.iconWidth, height: MacLayout.iconWidth)
                    .help(name).accessibilityLabel(name)
                    .onDrag { store.shareFileDrag(preview, revision: revision) }
                let apps = NSWorkspace.shared.urlsForApplications(toOpen: type)
                if !apps.isEmpty {
                    Menu(SettingsDeclaration.text("home-open-with")) {
                        ForEach(apps, id: \.self) { app in
                            Button(app.deletingPathExtension().lastPathComponent) {
                                Task { await store.openWith(preview, application: app, revision: revision) }
                            }
                        }
                    }.fixedSize()
                }
                if preview.cloud, !model.cloudFolders.isEmpty {
                    Menu(SettingsDeclaration.text("home-share-link")) {
                        ForEach(model.cloudFolders, id: \.path) { folder in
                            Button(folder.name) { Task { await store.shareInCloud(preview, in: folder, revision: revision) } }
                        }
                    }.fixedSize()
                }
            }.disabled(store.busy)
            if preview.cloud, !model.cloudFolders.isEmpty {
                Text(SettingsDeclaration.text("home-share-link-help")).foregroundStyle(supportingInk)
            }
        }
    }
}

/// The preview's lines, with the italics and bold the copied text carries.
enum SharePreview {
    @MainActor
    static func lines(_ lines: [String], rtf: String?) -> [AttributedString] {
        let rich = rtf.flatMap { rtf in
            NSAttributedString(rtf: Data(rtf.utf8), documentAttributes: nil)
        }
        return lines.map { line in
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
