import CIbisNative
import SwiftUI

struct EditorEndpointDetail: View {
    let endpoint: SettingsEditorEndpoint
    @State private var copied = false

    var body: some View {
        if let address = endpoint.address {
            LabeledContent {
                Button(PickerWords.text(copied ? .citationsEditorCopied : .citationsEditorCopy)) {
                    copied = withUtf8(address) { ibis_native_copy_text($0) }
                }
                .task(id: copied) {
                    guard copied else { return }
                    try? await Task.sleep(for: .seconds(2))
                    if !Task.isCancelled { copied = false }
                }
            } label: {
                Text(PickerWords.text(.citationsEditorAddress))
                Text(address).macTextStyle(.callout, monospaced: true).textSelection(.enabled)
                    .foregroundStyle(.secondary)
                Text(PickerWords.text(.citationsEditorAddressDescription)).macTextStyle(.callout)
                    .foregroundStyle(.secondary)
            }
        } else if let note = endpoint.note {
            Text(note).macTextStyle(.callout).foregroundStyle(.secondary)
        }
    }
}
