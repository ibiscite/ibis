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
                Text(PickerWords.text(.citationsEditorAddress)).foregroundStyle(NativeInk.labelText)
                Text(address).font(.callout.monospaced()).textSelection(.enabled)
                    .foregroundStyle(NativeInk.quietText)
                Text(PickerWords.text(.citationsEditorAddressDescription)).font(.callout)
                    .foregroundStyle(NativeInk.quietText)
            }
        } else if let note = endpoint.note {
            Text(note).font(.callout).foregroundStyle(NativeInk.quietText)
        }
    }
}
