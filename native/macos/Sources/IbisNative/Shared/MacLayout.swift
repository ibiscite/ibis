import AppKit
import SwiftUI

/// Component dimensions for the app's surfaces. System controls supply their
/// own sizes, fonts and corners.
enum MacLayout {
    static let iconWidth: CGFloat = 24
    static let appIconWidth: CGFloat = 56
    static let initialHeight = DesignTokens.gapPage * 2
    static let popoverWidth = CGFloat(LayoutTokens.pickerFormatPopover)
    /// The bird in About.
    static let aboutMark = appIconWidth + 2 * DesignTokens.gapRelated
    /// Welcome's preferred opening size.
    static let welcomeSize = CGSize(width: CGFloat(LayoutTokens.welcomeStageWidth), height: CGFloat(LayoutTokens.welcomeStageHeight))
    /// The bird's own colour, for Welcome's illustrations.
    static let welcomeInk = Color.ibisInk
    /// Sheets in the Ibis window: Review Changes, Share, Add Reference.
    static let sheetSize = CGSize(width: CGFloat(LayoutTokens.settingsWidth) - 2 * DesignTokens.gapPage,
                                  height: CGFloat(LayoutTokens.sheetHeight))
    /// Behind a badge or a diff line: the system colour, faint enough for primary text.
    static let tintOpacity = 0.18
    /// A hovered row's fill, and a Settings row's brief flash when search reveals it.
    static let hoverOpacity = 0.06
    static let flashOpacity = 0.15
    /// Settings' sidebar may widen this far past its token width.
    static let settingsSidebarMax: CGFloat = 280
    /// A free-text field or progress bar in a Settings row's trailing column.
    static let settingsFieldWidth: CGFloat = 240
    static let settingsProgressWidth = settingsFieldWidth / 2
    /// The new entry's BibTeX in the picker's addition card.
    static let codePreviewHeight: CGFloat = 128
    /// The sample page above the picker's list of formats; a longer one scrolls.
    static let samplePageHeight: CGFloat = 176
    /// Every Settings row is this tall at least: a title and its one help line.
    static let settingsRowHeight: CGFloat = 2 * iconWidth - DesignTokens.gapRelated
    /// The Ibis window opens at this size and shrinks to the minimum. Its
    /// sidebar starts wide enough for the list names and their counts.
    static let homeSize = CGSize(width: 1020, height: 660)
    static let homeMinimumSize = CGSize(width: 720, height: 480)
    /// The list keeps a readable width beside the details; the sidebar folds first.
    static let homeListMinimum: CGFloat = 340
    static let homeDetailsMinimum: CGFloat = 280
    static func needsBack(_ width: CGFloat, large: Bool) -> Bool {
        width < (homeListMinimum + homeDetailsMinimum) * (large ? 1.25 : 1)
    }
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

extension View {
    func primaryActionStyle() -> some View {
        buttonStyle(.borderedProminent).tint(MacLayout.selection(true))
    }
}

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

extension View {
    /// Folds the sidebar while the window is too narrow for it and the content, and brings it back with the room.
    /// A sidebar the person opens or closes stays as they left it.
    func foldsSidebar(_ columns: Binding<NavigationSplitViewVisibility>, below width: CGFloat) -> some View {
        modifier(SidebarFolding(columns: columns, needed: width))
    }
}

private struct SidebarFolding: ViewModifier {
    @Binding var columns: NavigationSplitViewVisibility
    let needed: CGFloat
    @State private var width = CGFloat.infinity
    @State private var folded = false

    func body(content: Content) -> some View {
        content
            .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
            .onChange(of: width < needed) { _, narrow in
                if narrow, columns != .detailOnly {
                    columns = .detailOnly
                    folded = true
                } else if !narrow, folded {
                    columns = .all
                    folded = false
                }
            }
    }
}
