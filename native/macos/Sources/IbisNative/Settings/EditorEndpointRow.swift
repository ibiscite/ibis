import CIbisNative
import SwiftUI

/// The editor endpoint's address and its Copy button, or why it is off. The
/// address holds the token, so it is shown only here and copied only on request.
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
                    copied = false
                }
            } label: {
                Text(PickerWords.text(.citationsEditorAddress)).foregroundStyle(NativeInk.labelText)
                Text(address).font(.callout.monospaced()).textSelection(.enabled)
                    .foregroundStyle(NativeInk.quietText)
                Text(PickerWords.text(.citationsEditorAddressDescription)).font(.callout)
                    .foregroundStyle(NativeInk.quietText)
            }
        } else if let problem = endpoint.problem {
            Text(PickerWords.text(problem == .portInUse ? .citationsEditorPortInUse : .citationsEditorBadSetting))
                .font(.callout)
                .foregroundStyle(NativeInk.quietText)
        }
    }
}
