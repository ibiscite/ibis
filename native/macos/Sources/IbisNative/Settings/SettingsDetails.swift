import AppKit
import SwiftUI

/// A Settings row whose whole label opens another page.
struct SettingsDisclosure<Label: View>: View {
    let action: () -> Void
    var value: String? = nil
    @ViewBuilder let label: () -> Label

    var body: some View {
        Button(action: action) {
            LabeledContent {
                HStack(spacing: DesignTokens.gapRelated) {
                    if let value {
                        Text(value).macTextStyle(.body).foregroundStyle(supportingInk)
                            .multilineTextAlignment(.trailing)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                    Image(systemName: "chevron.forward")
                        .macTextStyle(.subheadline)
                        .fontWeight(.semibold)
                        .foregroundStyle(supportingInk)
                        .accessibilityHidden(true)
                }
            } label: {
                label()
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// Native controls for the engine's live Settings declaration.
struct SettingsDetailContents: View {
    let target: SettingsDetailTarget
    @ObservedObject var model: SettingsModel
    let copyDiagnostics: () -> Void
    var title: ((String) -> Void)?
    /// Scrolls to a choice the arrow keys reach.
    var reveal: ((String) -> Void)?
    @State private var detail: SettingsDetailResult?
    @State private var problem: String?
    @State private var query = ""
    /// The choice the arrow keys are on while the search field has the keyboard.
    @State private var marked: String?

    private struct Read: Equatable {
        let query: String
        let revision: Int
    }

    var body: some View {
        Group {
            if let detail {
                if let prompt = detail.searchPrompt {
                    NativeTextField(text: query, placeholder: prompt, style: .search, command: moveOrChoose) {
                        query = $0
                        marked = nil
                    }
                }
                ForEach(Array(detail.groups.enumerated()), id: \.offset) { _, group in
                    Section {
                        ForEach(group.rows, id: \.id) { row($0, brandMark: detail.brandMark == true) }
                    } header: {
                        // A lone row that names its group says the title itself.
                        if let title = group.title, group.rows.count > 1 || group.rows.first?.label != title {
                            Text(title).macTextStyle(.headline).foregroundStyle(.primary)
                        }
                    }
                }
            } else if problem == nil {
                ProgressView().controlSize(.small)
            }
            if let problem {
                LabeledContent(problem) {
                    Button(SettingsDeclaration.text("settings-detail-refresh")) { model.refreshDetails() }
                }
            }
        }
        .task(id: Read(query: query, revision: model.detailRevision)) {
            do {
                if !query.isEmpty { try await Task.sleep(for: .milliseconds(120)) }
                let reply = try await model.engine.requestSettingsDetail(SettingsDetailRequest(
                    query: query.isEmpty ? nil : query, target: target
                ))
                try Task.checkCancellation()
                detail = reply
                title?(reply.title)
                problem = nil
            } catch where !Task.isCancelled {
                problem = pickerError(error)
            } catch {}
        }
    }

    private func row(_ row: SettingsDetailRow, brandMark: Bool) -> some View {
        Group {
            if brandMark {
                aboutHero(row)
            } else if isChoiceList, row.controls.count == 1, case let .button(action, title, _) = row.controls.first {
                choice(row, title: title, action: action)
            } else if row.controls.count == 1, case let .button(.openLink(address), _, _) = row.controls.first,
               let url = URL(string: address) {
                Link(destination: url) {
                    LabeledContent {
                        Image(systemName: "arrow.up.right").imageScale(.small).foregroundStyle(.secondary)
                            .accessibilityHidden(true)
                    } label: { rowLabel(row) }
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
            } else if row.controls.count == 1, case let .button(action, _, _) = row.controls.first, action.opensSettingsPage {
                SettingsDisclosure(action: { perform(action) }) { rowLabel(row) }
            } else if case let .button(action, _, _) = row.controls.first, action.opensSettingsPage {
                // Give navigation its own button. Connect and Forget must never
                // share a click target with the page they belong to.
                LabeledContent {
                    ForEach(Array(row.controls.dropFirst().enumerated()), id: \.offset) { _, control in
                        self.control(control, label: row.label)
                    }
                } label: {
                    SettingsDisclosure(action: { perform(action) }) { rowLabel(row) }
                }
                .accessibilityAction(named: Text(row.label)) { perform(action) }
            } else {
                LabeledContent {
                    ForEach(Array(row.controls.enumerated()), id: \.offset) { _, control in
                        self.control(control, label: row.label)
                    }
                } label: {
                    rowLabel(row)
                }
            }
        }
        .help([row.help, row.settingsKey].compactMap { $0 }.joined(separator: "\n"))
        .contextMenu {
            if let key = row.settingsKey {
                Button(SettingsDeclaration.text("settings-copy-key")) { _ = Diagnostics.copy(key) }
            }
        }
    }

    // In these catalogues the engine gives only the current choice a value.
    // Keep that localized state for VoiceOver, with a check in the same place
    // in every list instead of a column of identical Select buttons.
    private var isChoiceList: Bool {
        switch target {
        case .defaultFormat, .defaultKeyFormat, .citationLocale, .appFormat, .projectFormat, .zoteroProfile: true
        default: false
        }
    }

    /// The search field keeps the keyboard: the arrows go through the choices and Return takes one.
    private func moveOrChoose(_ command: Selector) -> Bool {
        guard isChoiceList, let rows = detail?.groups.flatMap(\.rows), !rows.isEmpty else { return false }
        let at = rows.firstIndex { $0.id == marked }
        switch command {
        case #selector(NSResponder.moveDown(_:)):
            marked = rows[min((at ?? -1) + 1, rows.count - 1)].id
        case #selector(NSResponder.moveUp(_:)):
            marked = rows[max((at ?? 1) - 1, 0)].id
        case #selector(NSResponder.insertNewline(_:)):
            // After typing, Return takes the first match, as in the picker.
            guard let row = at.map({ rows[$0] }) ?? (query.isEmpty ? nil : rows.first),
                  case let .button(action, _, _) = row.controls.first else { return false }
            perform(action)
            return true
        default:
            return false
        }
        if let marked, let row = rows.first(where: { $0.id == marked }) {
            reveal?(marked)
            AccessibilityNotification.Announcement(row.label).post()
        }
        return true
    }

    private func choice(_ row: SettingsDetailRow, title: String, action: SettingsDetailAction) -> some View {
        Button { perform(action) } label: {
            HStack(spacing: DesignTokens.gapRelated) {
                Image(systemName: "checkmark")
                    .fontWeight(.semibold)
                    .foregroundStyle(.tint)
                    .frame(width: DesignTokens.iconControl)
                    .opacity(row.value == nil ? 0 : 1)
                    .accessibilityHidden(true)
                Text(row.label)
                    .macTextStyle(.body)
                    .multilineTextAlignment(.leading)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .frame(maxWidth: .infinity, minHeight: DesignTokens.control, alignment: .leading)
            .background {
                if marked == row.id {
                    RoundedRectangle(cornerRadius: DesignTokens.radiusSmall)
                        .fill(Color(nsColor: .unemphasizedSelectedContentBackgroundColor))
                }
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(Text(verbatim: "\(title) · \(row.label)"))
        .accessibilityValue(Text(row.value ?? ""))
        .accessibilityAddTraits(row.value == nil ? [] : .isSelected)
    }

    /// About's first row, as a Mac app's About window lays it out: the bird,
    /// the name, the version, who made it, then its one button.
    private func aboutHero(_ row: SettingsDetailRow) -> some View {
        VStack(spacing: DesignTokens.gapRelated) {
            AboutBird()
            VStack(spacing: DesignTokens.gapTight) {
                Text(row.label).macTextStyle(.title2).fontWeight(.semibold)
                if let value = row.value {
                    Text(verbatim: value).macTextStyle(.subheadline).foregroundStyle(supportingInk)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            if let help = row.help {
                Text(help).macTextStyle(.subheadline).foregroundStyle(.primary)
                    .fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                ForEach(Array(row.controls.enumerated()), id: \.offset) { _, control in
                    self.control(control, label: row.label)
                }
            }
            .padding(.top, DesignTokens.gapTight)
            // The Demo, for presenting Ibis: kept here, out of the way, and in the Help menu.
            Button(SettingsDeclaration.text(SettingsDeclaration.onboarding.demo.title)) {
                NSApp.sendAction(Selector(("showDemo")), to: nil, from: nil)
            }
            .buttonStyle(.link)
            .macTextStyle(.subheadline)
        }
        .multilineTextAlignment(.center)
        .frame(maxWidth: .infinity)
        .padding(.vertical, DesignTokens.gapTight)
    }

    @ViewBuilder private func rowLabel(_ row: SettingsDetailRow) -> some View {
        Text(row.label).macTextStyle(.body)
        if let help = row.help, help != row.label, help != row.value {
            Text(help).macTextStyle(.subheadline).foregroundStyle(supportingInk)
        }
        if let value = row.value {
            Text(verbatim: value).macTextStyle(.subheadline).foregroundStyle(.primary).textSelection(.enabled)
        }
        if let timestamp = row.timestamp {
            Text(Date(timeIntervalSince1970: TimeInterval(timestamp)), format: .dateTime.locale(PickerWords.locale))
                .macTextStyle(.caption).foregroundStyle(supportingInk)
        }
    }

    @ViewBuilder private func control(_ control: SettingsDetailControl, label: String) -> some View {
        switch control {
        case let .button(action, title, main):
            // Only the page's main action takes the accent, as System Settings marks it.
            let button = Button(title) { perform(action) }
                .accessibilityLabel(Text(verbatim: "\(title) · \(label)"))
            if main {
                button.buttonStyle(.borderedProminent)
            } else {
                button
            }
        case let .toggle(action, on):
            BareSwitch(label, isOn: Binding(get: { on }, set: { _ in
                if let action { perform(action) }
            }))
            .disabled(action == nil)
        case let .choice(options, selected):
            Picker(label, selection: Binding(get: { selected }, set: { id in
                if let option = options.first(where: { $0.id == id }) { perform(option.action) }
            })) {
                ForEach(options, id: \.id) { option in
                    Text(option.label).tag(option.id)
                }
            }
            .labelsHidden()
        case let .secretEntry(title, placeholder, purpose):
            SettingsDetailEntry(label: label, title: title, placeholder: placeholder) { text in
                perform(.change(request: .enter(purpose: purpose, text: text), returnToParent: false))
            }
            .id(purpose)
        case let .universityDomain(title, placeholder):
            SettingsTextEntry(label: label, title: title, name: "", placeholder: placeholder) { domain in
                perform(.change(request: .setUniversityDomain(domain: domain), returnToParent: false))
            }
        case let .projectName(existing, title, name):
            SettingsTextEntry(label: label, title: title, name: name) { typed in
                perform(.change(request: .nameProject(existing: existing, name: typed), returnToParent: existing != nil))
            }
            .id(name)
        }
    }

    private func perform(_ action: SettingsDetailAction) {
        switch action {
        case let .navigate(target): model.details.append(target)
        case let .page(page): model.choose(page)
        case .refresh: model.refreshDetails()
        case let .change(request, back): model.applyDetail(request, back: back)
        case let .agent(request): model.changeAssistant(request)
        case let .copy(text): _ = Diagnostics.copy(text)
        case .copyDiagnostics: copyDiagnostics()
        case let .reveal(path):
            let url = URL(fileURLWithPath: path)
            if url.hasDirectoryPath { NSWorkspace.shared.open(url) }
            else { NSWorkspace.shared.activateFileViewerSelecting([url]) }
        case let .openLink(url):
            if let url = URL(string: url) { NSWorkspace.shared.open(url) }
        case let .pickFile(purpose): model.pickFile(purpose)
        case let .pickProjectFile(name): model.pickProjectFile(name)
        case let .installUserPath(directory): model.apply(.installCli(directory: directory))
        }
    }

}

private extension SettingsDetailAction {
    var opensSettingsPage: Bool {
        switch self {
        case .navigate, .page: true
        default: false
        }
    }
}

private struct SettingsDetailEntry: View {
    let label: String
    let title: String
    let placeholder: String
    let submit: (String) -> Void
    @State private var text = ""

    var body: some View {
        let field = SecureField(placeholder, text: $text)
            .textFieldStyle(.roundedBorder)
            .accessibilityLabel(label)
            .onSubmit(send)
        let button = Button(title, action: send)
            .disabled(text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
        ViewThatFits(in: .horizontal) {
            HStack { field.frame(minWidth: 220); button }
            VStack(alignment: .leading) { field; button }
        }
        .onDisappear { text = "" }
    }

    private func send() {
        let typed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !typed.isEmpty else { return }
        text = ""
        submit(typed)
    }
}

private struct SettingsTextEntry: View {
    let label: String
    let title: String
    let name: String
    var placeholder: String? = nil
    let submit: (String) -> Void
    @State private var text = ""

    private var typed: String { text.trimmingCharacters(in: .whitespacesAndNewlines) }

    var body: some View {
        let field = TextField(placeholder ?? label, text: $text)
            .accessibilityLabel(label)
            .labelsHidden()
            .textFieldStyle(.roundedBorder)
            .onSubmit(send)
        let button = Button(title, action: send)
            .disabled(typed.isEmpty || typed == name)
        ViewThatFits(in: .horizontal) {
            HStack { field.frame(minWidth: 180); button }
            VStack(alignment: .leading) { field; button }
        }
        .onAppear { text = name }
    }

    private func send() {
        let typed = typed
        guard !typed.isEmpty, typed != name else { return }
        if name.isEmpty { text = "" }
        submit(typed)
    }
}

/// The About bird: a click makes it hop and tells one ibis fact, the next one each time.
private struct AboutBird: View {
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var hops = 0
    @State private var showing = false
    private static let facts = ["about-fact-thoth", "about-fact-scarlet", "about-fact-bill", "about-fact-flight"]

    var body: some View {
        Button {
            // Each click hops and tells the next fact, even as the last one closes.
            hops += 1
            showing = true
        } label: {
            MacBrandMark(size: MacLayout.aboutMark)
                .keyframeAnimator(initialValue: Hop(), trigger: hops) { mark, hop in
                    mark.rotationEffect(.degrees(hop.tilt), anchor: .bottom).offset(y: hop.lift)
                } keyframes: { _ in
                    // With Reduce Motion the bird stays put; the fact still shows.
                    let motion: CGFloat = reduceMotion ? 0 : 1
                    KeyframeTrack(\.lift) {
                        SpringKeyframe(-6 * motion, duration: 0.14)
                        SpringKeyframe(0, duration: 0.3, spring: .bouncy)
                    }
                    KeyframeTrack(\.tilt) {
                        CubicKeyframe(-8 * motion, duration: 0.12)
                        CubicKeyframe(4 * motion, duration: 0.14)
                        SpringKeyframe(0, duration: 0.24)
                    }
                }
        }
        .buttonStyle(.plain)
        .pointerStyle(.link)
        .help(SettingsDeclaration.text("about-fact-label"))
        .accessibilityLabel(SettingsDeclaration.text("about-fact-label"))
        .popover(isPresented: $showing, arrowEdge: .trailing) {
            Text(SettingsDeclaration.text(Self.facts[max(hops - 1, 0) % Self.facts.count]))
                .fixedSize(horizontal: false, vertical: true)
                .frame(width: MacLayout.popoverWidth)
                .padding(DesignTokens.gapGroup)
        }
    }

    private struct Hop {
        var lift: CGFloat = 0
        var tilt: CGFloat = 0
    }
}
