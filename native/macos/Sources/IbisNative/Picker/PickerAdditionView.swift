import AppKit
import SwiftUI
import UniformTypeIdentifiers

enum PickerAdditionControl: Hashable {
    case destination(PickerActionId), chooseBibtex, openPDF, citeExisting, save, cite, cancel
}

struct PickerAdditionView: View {
    let addition: PickerAddition
    @ObservedObject var store: PickerStore
    let focus: FocusState<PickerControl?>.Binding
    @Environment(\.pickerLayout) private var scale

    var body: some View {
        PickerCardLayout(symbol: "text.badge.plus", name: "addition") {
            if let review = addition.review {
                HStack {
                    Text(review.target)
                        .macTextStyle(.headline)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .measured("addition.title")
                    Spacer()
                    places
                }
                GroupBox {
                    ScrollView {
                        Text(review.contents.trimmingCharacters(in: .newlines))
                            .macTextStyle(.caption, monospaced: true)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                    }
                }
                // Leave the provenance heading and its result together below the card.
                .frame(height: MacLayout.codePreviewHeight - 2 * DesignTokens.gapRelated)
                if let attachment = review.attachment {
                    Text("\(review.attachmentLabel) · \(attachment)")
                        .macTextStyle(.caption)
                        .lineLimit(2)
                }
                HStack {
                    Spacer()
                    button(review.cancelLabel, .cancel) { store.send(.cancelLookupPreview) }
                    let saves = store.screen?.enterAction == .confirmAddition
                    button(review.saveLabel, .save, prominent: saves && review.citeLabel == nil) {
                        store.send(.confirmLookup(confirm: review.confirm))
                    }
                    if let cite = review.citeLabel {
                        // The press Return sends: the engine saves, then hands back the citation.
                        button(cite, .cite, prominent: saves) { store.deliver(runAction: true) }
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
                        places
                    }
                }
                .padding(.top, scale.tightSpacing)
            }
        }
    }

    /// Where it can be saved instead, or at all.
    @ViewBuilder private var places: some View {
        if !addition.destinations.contains(where: { $0.id == .addLookupBibtex }) {
            button(addition.chooseBibtexLabel, .chooseBibtex) { store.chooseLookupBibtex() }
        }
        ForEach(addition.destinations, id: \.id) { action in
            button(action.label, .destination(action.id)) { store.run(action.id) }
        }
    }

    @ViewBuilder private func button(_ title: String, _ control: PickerAdditionControl, prominent: Bool = false,
                                     action: @escaping () -> Void) -> some View {
        let button = Button(action: action) {
            HStack {
                Text(title)
                if prominent { PickerKeycap(glyph: "↩", selected: true) }
            }
        }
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
        let chooses = !addition.destinations.contains { $0.id == .addLookupBibtex }
        let places = (chooses ? [.chooseBibtex] : []) + addition.destinations.map { PickerAdditionControl.destination($0.id) }
        if let review = addition.review {
            return places + (review.citeLabel == nil ? [.cancel, .save] : [.cancel, .save, .cite])
        }
        let controls: [PickerAdditionControl] = addition.openPdf == nil ? [] : [.openPDF]
        return controls + (addition.existing == nil ? places : [.citeExisting])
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
