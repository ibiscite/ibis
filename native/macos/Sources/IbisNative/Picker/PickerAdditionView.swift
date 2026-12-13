import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum PickerAdditionControl: Hashable {
    case destination(PickerActionId), chooseBibtex, openPDF, citeExisting, save, cancel
}

struct PickerAdditionView: View {
    let addition: PickerAddition
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding
    @Environment(\.pickerLayout) private var scale

    var body: some View {
        PickerCardLayout(symbol: "text.badge.plus", name: "addition") {
            if let review = addition.review {
                Text(review.target)
                    .macTextStyle(.headline)
                    .measured("addition.title")
                ScrollView {
                    Text(review.contents.trimmingCharacters(in: .newlines))
                        .macTextStyle(.caption, monospaced: true)
                        .textSelection(.enabled)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(scale.tightSpacing)
                }
                // Leave the provenance heading and its result together below the card.
                .frame(height: MacLayout.codePreviewHeight - 2 * DesignTokens.gapRelated)
                // Concentric with the card around it.
                .background(Color(nsColor: .textBackgroundColor),
                            in: scale.innerCardShape)
                if let attachment = review.attachment {
                    Text("\(review.attachmentLabel) · \(attachment)")
                        .macTextStyle(.caption)
                        .lineLimit(2)
                }
                HStack {
                    Spacer()
                    button(review.cancelLabel, .cancel) { store.send(.cancelLookupPreview) }
                    button(review.saveLabel, .save, prominent: store.screen?.enterAction == .confirmAddition) {
                        store.send(.confirmLookup(confirm: review.confirm))
                    }
                }
                .padding(.top, scale.tightSpacing)
            } else {
                Text(addition.citation)
                    .measured("addition.title")
                    .macTextStyle(.subheadline)
                    .textSelection(.enabled)
                    .lineLimit(4)
                    .help(addition.citation)
                HStack {
                    if let url = addition.openPdf.flatMap(URL.init(string:)) {
                        button(addition.openPdfLabel, .openPDF) { NSWorkspace.shared.open(url) }
                    }
                    Spacer()
                    if let item = addition.existing {
                        button(addition.citeExistingLabel, .citeExisting) { store.deliverRow(item) }
                    } else {
                        if !addition.destinations.contains(where: { $0.id == .addLookupBibtex }) {
                            button(addition.chooseBibtexLabel, .chooseBibtex) { store.chooseLookupBibtex() }
                        }
                        ForEach(addition.destinations, id: \.id) { action in
                            button(action.label, .destination(action.id)) { store.run(action.id) }
                        }
                    }
                }
                .padding(.top, scale.tightSpacing)
            }
        }
    }

    @ViewBuilder private func button(_ title: String, _ control: PickerAdditionControl, prominent: Bool = false,
                                     action: @escaping () -> Void) -> some View {
        let button = Button(title, action: action)
            .disabled(!store.settled)
            .pickerKeyboardFocus(enabled: store.settled, activate: action)
            .focused(focus, equals: .addition(control))
        if prominent {
            button.buttonStyle(.borderedProminent)
                .anchor(.additionSave, if: ReviewState.requested != nil)
        }
        else { button.buttonStyle(.bordered) }
    }
}

extension PickerStore {
    var additionControls: [PickerAdditionControl] {
        guard settled, let addition = screen?.addition, !inPalette else { return [] }
        if addition.review != nil { return [.cancel, .save] }
        var controls: [PickerAdditionControl] = addition.openPdf == nil ? [] : [.openPDF]
        if addition.existing != nil { return controls + [.citeExisting] }
        if !addition.destinations.contains(where: { $0.id == .addLookupBibtex }) {
            controls.append(.chooseBibtex)
        }
        return controls + addition.destinations.map { .destination($0.id) }
    }

    func chooseLookupBibtex() {
        guard settled, !choosingLibrary, let panel else { return }
        let chooser = NSOpenPanel()
        chooser.allowedContentTypes = [UTType(filenameExtension: "bib") ?? .data]
        chooser.canChooseDirectories = false
        chooser.allowsMultipleSelection = false
        let review = screen?.addition?.citation
        choosingLibrary = true
        chooser.beginSheetModal(for: panel) { [weak self] response in
            guard let self else { return }
            choosingLibrary = false
            if response == .OK, let url = chooser.url, screen?.addition?.citation == review {
                send(.lookupBibtex(path: url.standardizedFileURL.path))
            }
            restoreSearchFocus()
        }
    }
}
