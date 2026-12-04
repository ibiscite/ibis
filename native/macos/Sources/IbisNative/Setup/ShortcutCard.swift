import AppKit
import Combine
import SwiftUI

/// Keeps the opening keys in view while the person switches to their writing app.
@MainActor
final class ShortcutCard: NSPanel {
    private var registration: AnyCancellable?
    private var retry: Task<Void, Never>?

    init() {
        super.init(contentRect: .zero, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        isFloatingPanel = true
        level = .floating
        animationBehavior = .none
        isOpaque = false
        backgroundColor = .clear
        hasShadow = true
        hidesOnDeactivate = false
        isExcludedFromWindowsMenu = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    func show(shortcuts: OpeningShortcuts, changeShortcut: @escaping () -> Void) {
        let pointer = NSEvent.mouseLocation
        let screen = NSScreen.screens.first { $0.frame.contains(pointer) } ?? NSScreen.main
        // Active is published after the registration result and also on a layout change.
        registration = shortcuts.$active.sink { [weak self, weak shortcuts] active in
            guard let self, let shortcuts else { return }
            let taken = shortcuts.savedShortcutIsTaken
            let prompt: Prompt = if taken {
                .taken(shortcuts.wanted ?? .repoDefault)
            } else if let active {
                .ready(active)
            } else {
                .unavailable(shortcuts.registrationIssue ?? .missingShortcut)
            }
            present(prompt, on: screen, changeShortcut: changeShortcut)
            if taken {
                retryRegistration(of: shortcuts)
            } else {
                retry?.cancel()
                retry = nil
            }
        }
    }

    func hide() {
        registration = nil
        retry?.cancel()
        retry = nil
        if isVisible { orderOut(nil) }
        contentView = nil
    }

    func showForReview(taken: Bool, on screen: NSScreen?) {
        present(taken ? .taken(.repoDefault) : .ready(.repoDefault), on: screen) { [weak self] in self?.hide() }
    }

    private func retryRegistration(of shortcuts: OpeningShortcuts) {
        guard retry == nil else { return }
        // Retry while the card is showing a conflict.
        retry = Task { [weak shortcuts] in
            while !Task.isCancelled {
                do { try await Task.sleep(for: .seconds(1)) } catch { return }
                guard !Task.isCancelled, let shortcuts else { return }
                shortcuts.retryRegistration()
            }
        }
    }

    private enum Prompt {
        case ready(OpeningShortcut)
        case taken(OpeningShortcut)
        case unavailable(PickerWord)
    }

    private func present(_ prompt: Prompt, on screen: NSScreen?, changeShortcut: @escaping () -> Void) {
        guard let area = (screen ?? NSScreen.main)?.visibleFrame else { return }
        let words = SettingsDeclaration.shortcutCard
        let host = ShortcutCardHost(rootView: ShortcutCardView(prompt: prompt, words: words,
                                                               width: min(340, area.width),
                                                               close: { [weak self] in self?.hide() },
                                                               changeShortcut: changeShortcut))
        host.safeAreaRegions = []
        let size = host.fittingSize
        contentView = host
        setFrame(NSRect(x: area.midX - size.width / 2, y: area.maxY - size.height - 12,
                        width: size.width, height: size.height), display: true)
        if !isVisible { orderFrontRegardless() }
    }

    private final class ShortcutCardHost: NSHostingView<ShortcutCardView> {
        override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }
    }

    private struct ShortcutCardView: View {
        let prompt: Prompt
        let words: ShortcutCardWords
        let width: CGFloat
        let close: () -> Void
        let changeShortcut: () -> Void

        private var title: String {
            switch prompt {
            case .ready(let shortcut): SettingsDeclaration.text(words.title, shortcut.label)
            case .taken(let shortcut): SettingsDeclaration.text(words.taken, shortcut.label)
            case .unavailable(let issue): PickerWords.text(issue)
            }
        }

        private var showsInstructions: Bool {
            if case .ready = prompt { return true }
            return false
        }

        var body: some View {
            VStack(alignment: .leading, spacing: 10) {
                Text(title)
                    .font(.headline)
                    .accessibilityAddTraits(.isHeader)
                if showsInstructions {
                    Text(SettingsDeclaration.text(words.line))
                        .foregroundStyle(.secondary)
                }
                HStack {
                    Spacer()
                    Button(SettingsDeclaration.text(words.close), action: close)
                    if !showsInstructions {
                        Button(SettingsDeclaration.text(words.change), action: changeShortcut)
                            .buttonStyle(.borderedProminent)
                    }
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            .padding(16)
            .frame(width: width)
            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 16))
        }
    }
}
