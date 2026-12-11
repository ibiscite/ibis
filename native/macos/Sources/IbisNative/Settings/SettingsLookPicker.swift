import AppKit
import SwiftUI

/// A choice that is a look, shown rather than named: accent swatches as in
/// System Settings, or a small window per appearance. Each keeps its name for
/// VoiceOver and as its help tag.
struct SettingsLookPicker: View {
    let options: [SettingsOption]
    @Binding var selection: String
    let style: SettingsChoiceStyle

    var body: some View {
        HStack(alignment: .top, spacing: style == .swatches ? 6 : 12) {
            ForEach(options, id: \.id) { option in
                let name = SettingsDeclaration.text(option.label)
                let chosen = selection == option.id
                Button { selection = option.id } label: {
                    if style == .swatches {
                        swatch(option.id, chosen: chosen)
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
            .padding(3)
            .overlay(Circle().strokeBorder(chosen ? Color.secondary : .clear, lineWidth: 2))
            .contentShape(Circle())
    }

    private func thumbnail(_ id: String, name: String, chosen: Bool) -> some View {
        VStack(spacing: 4) {
            window(id)
                .frame(width: 58, height: 38)
                .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 6, style: .continuous)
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
        case "light": miniature(dark: false)
        case "dark": miniature(dark: true)
        default:
            miniature(dark: false).overlay(
                miniature(dark: true).mask(HStack(spacing: 0) { Color.clear; Color.black })
            )
        }
    }

    private func miniature(dark: Bool) -> some View {
        let ink = dark ? Color.white : Color.black
        return ZStack(alignment: .topLeading) {
            dark ? Color(white: 0.16) : Color(white: 0.97)
            VStack(alignment: .leading, spacing: 4) {
                Capsule().fill(ink.opacity(0.18)).frame(width: 40, height: 5)
                Capsule().fill(Color.accentColor.opacity(0.85)).frame(width: 46, height: 5)
                Capsule().fill(ink.opacity(0.18)).frame(width: 32, height: 5)
            }
            .padding(6)
        }
    }
}
