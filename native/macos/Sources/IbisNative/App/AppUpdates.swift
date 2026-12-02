import AppKit

@MainActor
final class AppUpdates {
    private let picker: () -> (PickerPanel, PickerStore)?

    init(picker: @escaping () -> (PickerPanel, PickerStore)?) {
        self.picker = picker
    }

    #if canImport(Sparkle)
    private lazy var updater = NightlyUpdater.make { [weak self] in
        guard let (panel, store) = self?.picker() else { return false }
        return !panel.pickerIsOpen && store.canRestartForUpdate
    }

    var restarting: Bool { updater?.restarting == true }
    var canTerminate: Bool { updater?.canTerminate != false }
    var restartItem: NSMenuItem? { updater?.restartItem }
    var releaseNotes: NSAttributedString? { updater?.releaseNotes }
    /// The updater's state for Copy Diagnostics.
    var diagnostics: UpdateFacts? {
        guard let updater else { return nil }
        return UpdateFacts(lastFailure: nil, lastGrantCheck: nil, staged: updater.restartItem != nil)
    }

    func start() { updater?.start() }
    #else
    var restarting: Bool { false }
    var canTerminate: Bool { true }
    var restartItem: NSMenuItem? { nil }
    var releaseNotes: NSAttributedString? { nil }
    var diagnostics: UpdateFacts? { nil }

    func start() {}
    #endif
}
