import SwiftUI

/// Use the same reference and result fields as the picker.
struct AppearancePreview: View {
    let preferences: SettingsPreferences
    let row: PickerRow

    var body: some View {
        ResultRow(row: row, highlighted: false, emphasized: false, added: false,
                  note: nil, number: nil, size: RowSize(preferences.density),
                  showItemType: preferences.showItemType)
        .environment(\.colorScheme, scheme ?? systemScheme)
        .environment(\.pickerScale, PickerScale(preferences.textSize))
        .tint(preferences.accent.pickerColor(contrast))
        .allowsHitTesting(false)
    }

    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.colorScheme) private var systemScheme

    private var scheme: ColorScheme? {
        switch preferences.appearance {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }
}
