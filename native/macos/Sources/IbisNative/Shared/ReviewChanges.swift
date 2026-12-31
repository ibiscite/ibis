import AppKit
import SwiftUI

private func label(_ kind: EntryChangeKind) -> String {
    switch kind {
    case .added: SettingsDeclaration.text("home-change-added")
    case .removed: SettingsDeclaration.text("home-change-removed")
    case .changed: SettingsDeclaration.text("home-change-changed")
    case .moved: SettingsDeclaration.text("home-change-moved")
    }
}

/// One view for every add, edit or delete to a library: a summary line, each
/// entry with its badge, field-level before → after, the unified diff on
/// request, and a footer whose button names the change.
struct ReviewChangesView: View {
    @ObservedObject var store: HomeStore
    let review: HomeStore.ChangeReview
    @State private var showsDiff = false

    @FocusState private var cancelFocused: Bool
    private var changes: ChangeSet { review.changes }

    var body: some View {
        switch changes.presentation {
        case .batch:
            VStack(alignment: .leading, spacing: DesignTokens.gapSection) {
                header
                Divider()
                if showsDiff {
                    UnifiedDiffView(diff: changes.diff)
                        .frame(idealHeight: MacLayout.sheetSize.height)
                } else {
                    // Measure the wrapped rows at the sheet width. Scroll only when
                    // they no longer fit alongside the header and actions.
                    ViewThatFits(in: .vertical) {
                        entries.fixedSize(horizontal: false, vertical: true)
                        ScrollView { entries }.frame(idealHeight: MacLayout.sheetSize.height)
                    }
                }
                actions
            }
            .padding(DesignTokens.gapSection)
            .frame(width: min(MacLayout.sheetSize.width, (store.window?.contentLayoutRect.width ?? MacLayout.homeSize.width) - 2 * DesignTokens.gapSection))
            .frame(maxHeight: MacLayout.sheetSize.height)
            .interactiveDismissDisabled(store.busy)
        case .inline, .diff:
            VStack(alignment: .leading, spacing: DesignTokens.gapGroup) {
                header
                Divider()
                if showsDiff || changes.presentation == .diff {
                    UnifiedDiffView(diff: changes.diff)
                        .frame(height: MacLayout.sheetSize.height / 2)
                } else {
                    entries
                }
                actions
            }
        case .unchanged:
            Text(changes.summary)
        }
    }

    private var header: some View {
        HStack(spacing: DesignTokens.gapGroup) {
            if changes.presentation == .batch {
                Image(systemName: changes.destructive ? "exclamationmark.triangle.fill" : "doc.text.magnifyingglass")
                    .font(.title)
                    .foregroundStyle(changes.destructive ? Color.orange : Color.accentColor)
                    .accessibilityHidden(true)
            }
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                if changes.presentation == .batch {
                    Text(SettingsDeclaration.text("home-review-changes"))
                        .macTextStyle(.title2).fontWeight(.semibold)
                        .accessibilityAddTraits(.isHeader)
                }
                Text(changes.summary).macTextStyle(.headline)
                Text(verbatim: (changes.file as NSString).abbreviatingWithTildeInPath)
                    .macTextStyle(.callout).foregroundStyle(supportingInk)
                    .lineLimit(1).truncationMode(.middle)
                    .help(changes.file).textSelection(.enabled)
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private var entries: some View {
        SteadyStack(count: changes.entries.count, spacing: DesignTokens.gapGroup) {
            ForEach(Array(changes.entries.enumerated()), id: \.offset) { index, entry in
                if index > 0 { Divider() }
                EntryChangeRow(entry: entry)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var actions: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: DesignTokens.gapRelated) {
                diffToggle
                Spacer()
                buttons
            }
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                diffToggle
                HStack {
                    Spacer()
                    buttons
                }
            }
        }
        .disabled(store.busy)
    }

    @ViewBuilder private var diffToggle: some View {
        if changes.presentation != .diff && !changes.diff.isEmpty {
            Toggle(SettingsDeclaration.text("home-show-diff"), isOn: $showsDiff).toggleStyle(.checkbox)
        }
    }

    @ViewBuilder private var buttons: some View {
        if store.busy { ProgressView().controlSize(.small) }
        Button(SettingsDeclaration.text("home-cancel")) { store.cancelReview(review) }
            .keyboardShortcut(.cancelAction)
            .focused($cancelFocused)
            .onAppear { cancelFocused = true }
        let apply = Button(changes.apply, role: changes.destructive ? .destructive : nil) { store.applyReview(review) }
            .anchor(.systemButton, if: ReviewState.requested != nil)
        if changes.destructive { apply } else { apply.primaryActionStyle() }
    }
}

/// An entry's key, its badge, and each field that changes.
struct EntryChangeRow: View {
    let entry: EntryChange

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            HStack(alignment: .firstTextBaseline, spacing: DesignTokens.gapRelated) {
                Text(entry.title ?? entry.displayKey).macTextStyle(.headline).textSelection(.enabled)
                Spacer(minLength: 0)
                ChangeBadge(kind: entry.change, label: label(entry.change)).fixedSize()
            }
            if entry.title != nil {
                Text(entry.displayKey).macTextStyle(.callout, monospaced: true)
                    .foregroundStyle(supportingInk).textSelection(.enabled)
            }
            if !entry.fields.isEmpty {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: DesignTokens.gapRelated,
                     verticalSpacing: DesignTokens.gapTight) {
                    ForEach(entry.fields, id: \.self) { field in
                        GridRow {
                            Text(field.field).foregroundStyle(supportingInk)
                                .gridColumnAlignment(.trailing)
                            if let before = field.before, let after = field.after {
                                FieldComparison(before: before, after: after)
                                    .accessibilityElement(children: .ignore)
                                    .accessibilityLabel(field.comparison)
                            } else {
                                Text(field.comparison)
                            }
                        }
                        .macTextStyle(.callout)
                        .textSelection(.enabled)
                    }
                }
            }
        }
        .accessibilityElement(children: .combine)
    }
}

/// The same reading order for a proposed key rename and a library edit.
struct FieldComparison: View {
    let before: String
    let after: String

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            line("−", before, .red)
            line("+", after, .green)
        }
        .textSelection(.enabled)
    }

    private func line(_ sign: String, _ value: String, _ tint: Color) -> some View {
        HStack(alignment: .firstTextBaseline, spacing: DesignTokens.gapRelated) {
            Text(verbatim: sign).fontWeight(.semibold).monospaced()
            Text(verbatim: value).fixedSize(horizontal: false, vertical: true)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .padding(.horizontal, DesignTokens.gapRelated)
        .padding(.vertical, DesignTokens.gapTight)
        .background(tint.opacity(MacLayout.tintOpacity), in: .rect(cornerRadius: DesignTokens.radiusSmall))
    }
}

/// Added, removed, changed or moved, as a small tinted label. The word says
/// it too, so colour is never the only signal.
struct ChangeBadge: View {
    let kind: EntryChangeKind
    let label: String

    var body: some View {
        Pill(text: label, tint: tint)
    }

    private var tint: Color {
        switch kind {
        case .added: Color(nsColor: .systemGreen)
        case .removed: Color(nsColor: .systemRed)
        case .changed: Color(nsColor: .systemBlue)
        case .moved: Color(nsColor: .systemGray)
        }
    }
}

/// The change as `diff -u` writes it, in monospace with system red and green
/// behind removed and added lines; the text keeps the primary ink.
struct UnifiedDiffView: View {
    let diff: String

    var body: some View {
        let lines = diff.split(separator: "\n", omittingEmptySubsequences: false)
        ScrollView([.vertical, .horizontal]) {
            SteadyStack(count: lines.count, spacing: 0) {
                ForEach(Array(lines.enumerated()), id: \.offset) { _, line in
                    Text(line.isEmpty ? " " : String(line))
                        .macTextStyle(.body, monospaced: true)
                        .fixedSize()
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .padding(.horizontal, DesignTokens.gapSection)
                        .background(tint(line))
                }
            }
            .padding(.vertical, DesignTokens.gapRelated)
            .textSelection(.enabled)
        }
    }

    private func tint(_ line: Substring) -> Color {
        if line.hasPrefix("+++") || line.hasPrefix("---") { return .clear }
        if line.hasPrefix("+") { return Color(nsColor: .systemGreen).opacity(MacLayout.tintOpacity) }
        if line.hasPrefix("-") { return Color(nsColor: .systemRed).opacity(MacLayout.tintOpacity) }
        if line.hasPrefix("@@") { return Color(nsColor: .quaternaryLabelColor) }
        return .clear
    }
}
