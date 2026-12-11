import AppKit
import SwiftUI

/// Spacing for the app's own surfaces and content rails. System controls
/// supply their own sizes, fonts, and corners.
enum MacLayout {
    static let tightSpacing: CGFloat = 4
    static let spacing = 2 * tightSpacing
    static let columnGap = spacing + tightSpacing
    static let inset = CGFloat(LayoutTokens.pickerInset)
    static let windowInset = inset + spacing
    /// The grouped Form's own margin, for controls that line up with its rows.
    static let formInset = inset + tightSpacing

    static let corner: CGFloat = 22
    static let iconWidth: CGFloat = 24
    static let appIconWidth: CGFloat = 56
    static let initialHeight = windowInset * 2
    static let popoverWidth = CGFloat(LayoutTokens.pickerFormatPopover)
    /// The bird above Welcome's title, a step larger than About's.
    static let welcomeMark = appIconWidth + 2 * spacing
    /// Welcome's fixed size at 3:2: Settings' height less a form inset above
    /// and below, so the densest step (the library) fills it with a form
    /// inset of room and the lighter steps don't float.
    static let welcomeSize = CGSize(width: welcomeHeight * 3 / 2, height: welcomeHeight)
    private static let welcomeHeight = CGFloat(LayoutTokens.settingsHeight) - 2 * formInset
    /// The illustration on Welcome's light steps, the intro and the last.
    static let welcomeHero = 2 * appIconWidth
    /// The bird's own colour, for Welcome's illustrations.
    static let welcomeInk = Color.ibisInk
    /// The soft wash of the bird's colour behind Welcome's hero.
    static let welcomeWash = Color.ibisInk.opacity(tintOpacity / 2)
    /// Sheets in the Ibis window: Review Changes, Share, Add Reference.
    static let sheetSize = CGSize(width: CGFloat(LayoutTokens.settingsWidth) - 2 * windowInset,
                                  height: CGFloat(LayoutTokens.welcomeHeight))
    /// Behind a badge or a diff line: the system colour, faint enough for primary text.
    static let tintOpacity = 0.18
    /// A hovered row's fill, and a Settings row's brief flash when search reveals it.
    static let hoverOpacity = 0.06
    static let flashOpacity = 0.15
    /// The thinnest gap: between a row's lines, and above and below a key cap's glyph.
    static let hairline: CGFloat = 1
    /// A pill's padding around its words: count and change badges.
    static let pillInset = CGSize(width: tightSpacing + tightSpacing / 2, height: tightSpacing / 4)
    /// Settings' sidebar may widen this far past its token width.
    static let settingsSidebarMax: CGFloat = 280
    /// A free-text field or progress bar in a Settings row's trailing column.
    static let settingsFieldWidth: CGFloat = 240
    static let settingsProgressWidth = settingsFieldWidth / 2
    /// The app icon the permission guide asks people to drag.
    static let dragIconWidth = appIconWidth + spacing
    /// The new entry's BibTeX in the picker's addition card.
    static let codePreviewHeight: CGFloat = 128
    /// The rounded square behind a sidebar symbol, as System Settings draws it.
    static let sidebarIcon: CGFloat = iconWidth - tightSpacing
    static let sidebarIconCorner: CGFloat = tightSpacing + tightSpacing / 2
    /// Every Settings row is this tall at least: a title and its one help line.
    static let settingsRowHeight: CGFloat = 2 * iconWidth - spacing
    /// How far a row that depends on the switch above it sits in.
    static let settingsDependentIndent: CGFloat = 16
    /// The Ibis window opens at this size and shrinks to the minimum. Its
    /// sidebar opens at the narrow end and widens up to Settings' sidebar.
    static let homeSize = CGSize(width: 900, height: 600)
    static let homeMinimumSize = CGSize(width: 720, height: 480)
    static let homeSidebarWidth = CGFloat(196)...CGFloat(LayoutTokens.settingsMacSidebar)

    static func selection(_ emphasized: Bool) -> Color {
        Color(nsColor: emphasized ? .selectedContentBackgroundColor : .unemphasizedSelectedContentBackgroundColor)
    }

    static func selectionInk(_ emphasized: Bool, otherwise: Color = .primary) -> Color {
        emphasized ? Color(nsColor: .alternateSelectedControlTextColor) : otherwise
    }
}

/// Secondary text that keeps the system's hierarchy yet stays legible on pale
/// grouped forms and on glass: bylines, help lines and captions.
let supportingInk = Color.secondary.mix(with: .primary, by: 0.26)

extension Color {
    /// Ibis red (`--ibis` in tokens.css, from brand/settings.json): the one place it is named.
    static let ibisScarlet = Color(red: 194 / 255, green: 58 / 255, blue: 28 / 255)
    /// Scarlet 400, the brand's red on dark backgrounds (brand/README.md).
    static let ibisScarletOnDark = Color(red: 242 / 255, green: 85 / 255, blue: 47 / 255)
    /// Ibis red as ink: Scarlet 600 in light appearance, Scarlet 400 in dark.
    static let ibisInk = Color(nsColor: NSColor(name: nil) { appearance in
        NSColor(appearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua ? ibisScarletOnDark : ibisScarlet)
    })
}

/// The compact Ibis bird, where the square app icon would feel heavy:
/// Welcome's header and About. The tiled app icon stays where macOS expects one.
struct MacBrandMark: View {
    @Environment(\.colorScheme) private var scheme
    var size = MacLayout.appIconWidth

    private static let light = mark("ibis-mark-512")
    private static let dark = mark("ibis-mark-on-dark-512")

    private static func mark(_ name: String) -> NSImage? {
        Bundle.main.url(forResource: name, withExtension: "png").flatMap(NSImage.init(contentsOf:))
    }

    var body: some View {
        if let mark = scheme == .dark ? Self.dark : Self.light {
            Image(nsImage: mark).resizable().scaledToFit()
                .frame(width: size, height: size)
                .accessibilityHidden(true)
        }
    }
}
