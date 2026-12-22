import SwiftUI

struct LoginItemNotice: View {
    @ObservedObject var item: LoginItem

    var body: some View {
        if let message {
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                Text(message).foregroundStyle(.secondary)
                Button(PickerWords.text(.openSystemSettings)) { item.openSystemSettings() }
                if item.status == .needsApproval {
                    Button(PickerWords.text(.loginItemRemove), role: .destructive) {
                        item.setEnabled(false)
                    }
                }
            }
            .buttonStyle(.borderless)
        }
    }

    private var message: String? {
        let name = Bundle.main.object(forInfoDictionaryKey: "CFBundleDisplayName") as? String
            ?? PickerWords.text(.app)
        if item.refused { return PickerWords.text(.loginItemRefused, name) }
        switch item.status {
        case .needsApproval: return PickerWords.text(.loginItemNeedsApproval, name)
        case .unavailable: return PickerWords.text(.loginItemUnavailable, name)
        case .off, .on: return nil
        }
    }
}
