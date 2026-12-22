import AppKit
import SwiftUI

/// A choice that is a look, shown rather than named: accent swatches as in
/// System Settings, a small window per appearance or density, or "Aa" per text
/// size. Each keeps its name for VoiceOver and as its help tag.
struct SettingsLookPicker: View {
    let options: [SettingsOption]
    @Binding var selection: String
    let style: SettingsChoiceStyle

    var body: some View {
        HStack(alignment: .top, spacing: style == .swatches ? DesignTokens.gapTight : DesignTokens.gapGroup) {
            ForEach(options, id: \.id) { option in
                let name = SettingsDeclaration.text(option.label)
                let chosen = selection == option.id
                Button { selection = option.id } label: {
                    if style == .swatches {
                        swatch(option.id, chosen: chosen)
                    } else if style == .samples {
                        sample(option.id, name: name, chosen: chosen)
                    } else {
                        thumbnail(option.id, name: name, chosen: chosen)
                    }
                }
                .buttonStyle(.plain)
                .help(name)
                .accessibilityLabel(name)
                .accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
    }

    private func swatch(_ id: String, chosen: Bool) -> some View {
        Circle()
            .fill(id == "ibis" ? Color.ibisScarlet : Color(nsColor: .controlAccentColor))
            .frame(width: 16, height: 16)
            .overlay(Circle().strokeBorder(.black.opacity(0.12), lineWidth: 1))
            .padding(DesignTokens.gapTight)
            .overlay(Circle().strokeBorder(chosen ? Color.secondary : .clear, lineWidth: 2))
            .contentShape(Circle())
    }

    /// "Aa" at the size the choice gives, over its name.
    private func sample(_ id: String, name: String, chosen: Bool) -> some View {
        VStack(spacing: DesignTokens.gapTight) {
            Text(verbatim: "Aa")
                .font(.system(size: id == "smaller" ? 12 : id == "larger" ? 19 : 15, weight: .medium))
                .frame(width: 44, height: 26, alignment: .bottom)
                .accessibilityHidden(true)
            Text(name).macTextStyle(.subheadline).foregroundStyle(chosen ? .primary : .secondary)
        }
        .padding(.horizontal, DesignTokens.gapTight)
        .background(RoundedRectangle(cornerRadius: DesignTokens.radiusSmall, style: .continuous)
            .strokeBorder(chosen ? Color.accentColor : .clear, lineWidth: 2))
        .contentShape(Rectangle())
    }

    private func thumbnail(_ id: String, name: String, chosen: Bool) -> some View {
        VStack(spacing: DesignTokens.gapTight) {
            window(id)
                .frame(width: 58, height: 38)
                .clipShape(RoundedRectangle(cornerRadius: DesignTokens.radiusSmall, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: DesignTokens.radiusSmall, style: .continuous)
                        .strokeBorder(chosen ? Color.accentColor : Color.secondary.opacity(0.35),
                                      lineWidth: chosen ? 2 : 1)
                )
            Text(name).macTextStyle(.subheadline).foregroundStyle(chosen ? .primary : .secondary)
        }
        .contentShape(Rectangle())
    }

    /// Light, dark, or the light window with its right half dark for following the system.
    @ViewBuilder private func window(_ id: String) -> some View {
        switch id {
        case "comfortable", "compact": rows(compact: id == "compact")
        case "light": miniature(dark: false)
        case "dark": miniature(dark: true)
        default:
            miniature(dark: false).overlay(
                miniature(dark: true).mask(HStack(spacing: 0) { Color.clear; Color.black })
            )
        }
    }

    /// Result rows as the picker lists them, the first chosen: two lines each, or one.
    private func rows(compact: Bool) -> some View {
        ZStack(alignment: .topLeading) {
            Color(nsColor: .controlBackgroundColor)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                ForEach(0..<(compact ? 4 : 2), id: \.self) { row in
                    VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                        Capsule().fill(Color.primary.opacity(0.45)).frame(width: 32, height: 3)
                        if !compact {
                            Capsule().fill(Color.primary.opacity(0.2)).frame(width: 22, height: 3)
                        }
                    }
                    .padding(.horizontal, DesignTokens.gapTight)
                    .padding(.vertical, DesignTokens.gapTight)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(row == 0 ? Color.accentColor.opacity(0.3) : .clear,
                                in: RoundedRectangle(cornerRadius: DesignTokens.radiusSmall, style: .continuous))
                }
            }
            .padding(DesignTokens.gapTight)
        }
    }

    private func miniature(dark: Bool) -> some View {
        let ink = dark ? Color.white : Color.black
        return ZStack(alignment: .topLeading) {
            dark ? Color(white: 0.16) : Color(white: 0.97)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Capsule().fill(ink.opacity(0.18)).frame(width: 40, height: 5)
                Capsule().fill(Color.accentColor.opacity(0.85)).frame(width: 46, height: 5)
                Capsule().fill(ink.opacity(0.18)).frame(width: 32, height: 5)
            }
            .padding(DesignTokens.gapTight)
        }
    }
}
