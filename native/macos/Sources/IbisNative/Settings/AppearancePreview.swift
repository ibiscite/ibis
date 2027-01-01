import SwiftUI

/// Use the real picker row, including its density and the details chosen in Settings.
/// The panel tracks the relative window sizes while keeping the text at reading size.
struct AppearancePreview: View {
    let preferences: SettingsPreferences
    let row: PickerRow
    @Environment(\.colorSchemeContrast) private var contrast
    @Environment(\.colorScheme) private var systemScheme
    @Environment(\.accessibilityReduceTransparency) private var solid
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var availableWidth: CGFloat = 0

    var body: some View {
        let scale = PickerScale(window: preferences.pickerSize, text: preferences.textSize)
        let ratio = LayoutTokens.pickerFrame(preferences.pickerSize).width / LayoutTokens.pickerFrame(.large).width
        VStack(spacing: 0) {
            HStack(spacing: scale.spacing) {
                MacBrandMark(size: scale.iconWidth)
                Text(SettingsDeclaration.text(SettingsDeclaration.onboarding.demo.library))
                    .font(scale.font(.callout).weight(.medium)).foregroundStyle(supportingInk)
                Spacer(minLength: 0)
            }
            .padding(.horizontal, scale.inset)
            .padding(.vertical, scale.spacing)
            Divider().padding(.horizontal, scale.spacing)
            ResultRow(row: row, highlighted: false, emphasized: false, added: false,
                      note: nil, size: preferences.density, showItemType: preferences.showItemType)
                .padding(.horizontal, scale.spacing)
                .padding(.vertical, scale.tightSpacing)
                .allowsHitTesting(false)
                .accessibilityElement(children: .ignore)
                .accessibilityLabel(Text(verbatim: row.title))
                .accessibilityValue(Text(verbatim: [row.fullByline, preferences.density == .large ? row.about : nil]
                    .compactMap { $0 }.joined(separator: " · ")))
        }
        .frame(maxWidth: max(MacLayout.homeListMinimum, availableWidth * ratio))
        .background {
            if solid || contrast == .increased {
                scale.cardShape.fill(Color(nsColor: .textBackgroundColor))
                    .overlay { scale.cardShape.strokeBorder(.primary) }
            } else {
                Color.clear.glassEffect(.regular, in: scale.cardShape)
            }
        }
        .animation(reduceMotion ? nil : .snappy, value: preferences.pickerSize)
        .padding(.vertical, scale.iconGap)
        .frame(maxWidth: .infinity)
        .background {
            if !solid && contrast != .increased {
                LinearGradient(colors: [.ibisInk.opacity(0.15), .clear], startPoint: .top, endPoint: .bottom)
                    .clipShape(scale.cardShape)
            }
        }
        .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { availableWidth = $0 }
        .font(scale.font(.body))
        .environment(\.pickerScale, scale)
        .environment(\.colorScheme, scheme)
    }

    private var scheme: ColorScheme {
        switch preferences.appearance {
        case .system: systemScheme
        case .light: .light
        case .dark: .dark
        }
    }
}

struct SettingsDemoButton: View {
    var body: some View {
        let demo = SettingsDeclaration.onboarding.demo
        Button(SettingsDeclaration.text(demo.title), systemImage: "play.fill", action: IbisApplication.showDemo)
            .help(SettingsDeclaration.text(demo.line))
    }
}

/// A miniature picker in each scheme. System follows the Mac, shown split
/// between both schemes. The form falls back to a menu at narrow widths.
struct AppearanceChoices: View {
    let options: [SettingsCatalogueOption]
    @Binding var selection: String

    var body: some View {
        HStack(spacing: DesignTokens.gapGroup) {
            ForEach(options, id: \.id) { option in
                let selected = selection == option.id
                Button { selection = option.id } label: {
                    VStack(spacing: DesignTokens.gapTight) {
                        ZStack {
                            miniature(option.id)
                                .environment(\.colorScheme, option.id == Appearance.dark.rawValue ? .dark : .light)
                            if option.id == Appearance.system.rawValue {
                                miniature(option.id, measureSymbol: false)
                                    .environment(\.colorScheme, .dark)
                                    .mask { HStack(spacing: 0) { Color.clear; Color.black } }
                            }
                        }
                        .frame(width: 72, height: 46)
                        .clipShape(.rect(cornerRadius: DesignTokens.radiusControl))
                        .overlay {
                            RoundedRectangle(cornerRadius: DesignTokens.radiusControl)
                                .strokeBorder(selected ? Color.accentColor : Color(nsColor: .separatorColor),
                                              lineWidth: selected ? 3 : 1)
                        }
                        Text(option.label).macTextStyle(.subheadline)
                            .foregroundStyle(Color(nsColor: .labelColor))
                    }
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(option.label))
                .accessibilityAddTraits(selected ? .isSelected : [])
            }
        }
    }

    private func miniature(_ id: String, measureSymbol: Bool = true) -> some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            HStack(spacing: DesignTokens.gapTight) {
                Image(systemName: "magnifyingglass").font(.system(size: 7, weight: .bold))
                    .anchor(.symbol("appearance-search-\(id)"), if: measureSymbol && ReviewState.requested != nil)
                Capsule().frame(width: 18, height: 2)
            }
            Capsule().fill(.tint).frame(height: 5)
            Capsule().frame(width: 30, height: 2)
        }
        .foregroundStyle(.secondary)
        .padding(DesignTokens.gapTight)
        .background(.background, in: .rect(cornerRadius: DesignTokens.radiusSmall))
        .padding(DesignTokens.gapRelated)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(Color.secondary.opacity(MacLayout.tintOpacity).gradient)
    }
}
