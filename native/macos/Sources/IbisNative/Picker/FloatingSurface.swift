import AppKit
import Combine

/// The picker's one sheet of Liquid Glass over whatever the person works in. A frosted layer inside
/// the glass keeps small text readable over a picture and lets the document's colours through; a
/// tint of the glass itself turns grey while another window has the keyboard.
final class FloatingSurface: NSView {
    /// The system's own window corner. The rows' cards sit inside it with their smaller one.
    static let radius: CGFloat = 26
    private let glass = NSGlassEffectView()
    private let frost = NSView()
    private var displayOptions: AnyCancellable?

    init(content: NSView) {
        super.init(frame: .zero)
        // The window's shadow follows this clip. Active glass alone casts a square one.
        for view in [self, frost] {
            view.wantsLayer = true
            view.layer?.cornerRadius = Self.radius
            view.layer?.cornerCurve = .continuous
            view.clipsToBounds = true
        }
        glass.cornerRadius = Self.radius
        glass.contentView = frost
        addSubview(glass)
        // Keep the text above the frost so glass vibrancy cannot recolour it.
        addSubview(content)
        content.translatesAutoresizingMaskIntoConstraints = false
        NSLayoutConstraint.activate([
            content.leadingAnchor.constraint(equalTo: leadingAnchor),
            content.trailingAnchor.constraint(equalTo: trailingAnchor),
            content.topAnchor.constraint(equalTo: topAnchor),
            content.bottomAnchor.constraint(equalTo: bottomAnchor)
        ])
        refresh()
        displayOptions = NSWorkspace.shared.notificationCenter
            .publisher(for: NSWorkspace.accessibilityDisplayOptionsDidChangeNotification)
            .sink { [weak self] _ in self?.refresh() }
    }

    required init?(coder: NSCoder) { nil }

    private func refresh() {
        let workspace = NSWorkspace.shared
        effectiveAppearance.performAsCurrentDrawingAppearance {
            let dark = effectiveAppearance.bestMatch(from: [.aqua, .darkAqua]) == .darkAqua
            let sheet = workspace.accessibilityDisplayShouldReduceTransparency ? NSColor.windowBackgroundColor
                : NSColor(white: dark ? 0.12 : 1, alpha: workspace.accessibilityDisplayShouldIncreaseContrast ? 0.85 : 0.54)
            frost.layer?.backgroundColor = sheet.cgColor
            frost.layer?.borderWidth = workspace.accessibilityDisplayShouldIncreaseContrast ? 1 : 0
            frost.layer?.borderColor = NSColor.separatorColor.cgColor
        }
    }

    override func viewDidChangeEffectiveAppearance() {
        super.viewDidChangeEffectiveAppearance()
        refresh()
    }

    override func layout() {
        super.layout()
        positionContent()
    }

    override func setFrameSize(_ newSize: NSSize) {
        super.setFrameSize(newSize)
        // AppKit can display a resized window before its deferred layout pass.
        positionContent()
        // The shadow follows the glass at the new size, not the last one.
        window?.invalidateShadow()
    }

    private func positionContent() {
        for view in [glass, frost] where view.frame != bounds { view.frame = bounds }
    }
}
