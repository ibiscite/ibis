import SwiftUI

/// One calm card for every state the picker explains: the day's tip, the
/// sample library, no matches, a library that cannot be read. The engine
/// supplies the words and the one action; the card sits on the rows' edge.
struct PickerStateCard: View {
    struct Action {
        let title: String
        var enabled = true
        var key: PickerActionKey?
        let perform: () -> Void
    }

    @Environment(\.pickerLayout) private var scale
    let symbol: String
    let title: String
    var line: String?
    var primary: Action?
    var link: Action?
    var prominent = false
    var showsKeys = false
    /// The keyboard can move to the primary action from search.
    var focus: FocusState<PickerControl?>.Binding?
    var primaryControl: PickerControl?
    /// A card that owns the panel takes the footer's control size for its actions.
    var controlSize: ControlSize?
    var surface: PickerSurface = .card()
    var dismiss: (() -> Void)?

    var body: some View {
        PickerCardLayout(symbol: symbol, name: title, controlSize: controlSize, surface: surface, dismiss: dismiss) {
            Text(title).macTextStyle(.headline).lineLimit(1).truncationMode(.middle)
                .measured("card.title \(title)")
                .accessibilityAddTraits(.isHeader)
            if let line {
                // Primary ink: secondary text on glass within glass falls below 4.5:1.
                // Room for the whole text a lookup would send.
                Text(line).macTextStyle(.subheadline).lineLimit(8)
                    .fixedSize(horizontal: false, vertical: true)
                    .help(line)
            }
            if primary != nil || link != nil {
                HStack(spacing: scale.spacing) {
                    if let primary {
                        primaryButton(primary)
                            .anchor(.recoveryAction(primary.title), if: ReviewState.requested != nil)
                            .pickerKeyHint(primary.key, shown: showsKeys && primary.enabled)
                    }
                    if let link {
                        Button(link.title, action: link.perform)
                            .buttonStyle(.bordered)
                            .disabled(!link.enabled)
                            .anchor(.recoveryAction(link.title), if: ReviewState.requested != nil)
                            .pickerKeyHint(link.key, shown: showsKeys && link.enabled)
                    }
                }
                .lineLimit(1)
                .padding(.top, scale.tightSpacing)
            }
        }
    }

    @ViewBuilder private func primaryButton(_ primary: Action) -> some View {
        let button = Button(primary.title, action: primary.perform)
        if prominent {
            focusable(button.buttonStyle(.borderedProminent), primary)
        } else {
            focusable(button.buttonStyle(.bordered), primary)
        }
    }

    @ViewBuilder private func focusable(_ button: some View, _ primary: Action) -> some View {
        let button = button.disabled(!primary.enabled)
        if let focus, let primaryControl {
            button.pickerKeyboardFocus(enabled: primary.enabled, activate: primary.perform)
                .focused(focus, equals: primaryControl)
        } else {
            button
        }
    }
}

/// A card on the picker's columns: its symbol in the icon column, set in the
/// title's style and on its baseline; its words and controls in the text
/// column; a dismiss × in the action column. In-content controls take the
/// card size, a step quieter than the footer's.
struct PickerCardLayout<Content: View>: View {
    @Environment(\.pickerLayout) private var scale
    let symbol: String
    let name: String
    var controlSize: ControlSize?
    var surface: PickerSurface = .card()
    var dismiss: (() -> Void)?
    @ViewBuilder let content: Content

    var body: some View {
        PickerIconLine {
            PickerSymbol(name: symbol)
                .macTextStyle(.headline)
                .foregroundStyle(.secondary)
                .measured("card.icon \(name)")
        } content: {
            VStack(alignment: .leading, spacing: scale.tightSpacing) { content }
        } trailing: {
            if let dismiss {
                RowButton(symbol: "xmark", label: .dismissNotice, ink: .secondary, animatesSymbol: false, perform: dismiss)
            }
        }
        .controlSize(controlSize ?? scale.cardControlSize)
        .padding(.vertical, scale.spacing)
        .pickerSurface(surface, measured: "card \(name)")
        .accessibilityElement(children: .contain)
    }
}

extension View {
    /// The one picker card: glass at the rows' corner, for state cards, the
    /// citation shelf and the addition card. It sits on the rows' edge.
    func pickerCard(interactive: Bool = false) -> some View {
        modifier(PickerCard(interactive: interactive))
    }

    /// Puts content on the picker's columns. Its surface sits the row inset in from the
    /// panel's edges and the content keeps the panel's inset, so words line up on the
    /// text column whatever they sit on. Callers give only their vertical padding.
    func pickerSurface(_ surface: PickerSurface = .bare, measured name: String? = nil) -> some View {
        modifier(PickerSurfaceInset(surface: surface, name: name))
    }
}

/// What a picker surface draws behind its content.
enum PickerSurface {
    case bare
    case fill(Color)
    case card(interactive: Bool = false)
}

private struct PickerSurfaceInset: ViewModifier {
    @Environment(\.pickerLayout) private var scale
    let surface: PickerSurface
    let name: String?

    func body(content: Content) -> some View {
        let padded = content.padding(.horizontal, scale.inset - scale.rowInset)
        Group {
            switch surface {
            case .bare: padded
            case let .fill(color): padded.background(color, in: scale.cardShape)
            case let .card(interactive): padded.pickerCard(interactive: interactive)
            }
        }
        .anchor(.measure(name ?? ""), if: name != nil && ReviewState.requested != nil)
        .padding(.horizontal, scale.rowInset)
    }
}

private struct PickerCard: ViewModifier {
    let interactive: Bool
    @Environment(\.pickerLayout) private var scale
    @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

    func body(content: Content) -> some View {
        if reduceTransparency {
            // Solid, as the system draws its own surfaces when transparency is reduced.
            content.background(Color(nsColor: .controlBackgroundColor), in: scale.cardShape)
                .overlay { scale.cardShape.strokeBorder(Color(nsColor: .separatorColor)) }
        } else {
            content.glassEffect(.regular.interactive(interactive), in: scale.cardShape)
        }
    }
}
