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
                Text(SettingsDeclaration.text("home-review-changes")).macTextStyle(.headline).accessibilityAddTraits(.isHeader)
                header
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
            .padding()
            .frame(width: MacLayout.sheetSize.width)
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
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            // Keep the file name readable even in the narrow Library inspector.
            Text(verbatim: changes.file)
                .fontWeight(.medium)
                .lineLimit(1)
                .truncationMode(.middle)
                .help(changes.file)
                .textSelection(.enabled)
            HStack(spacing: DesignTokens.gapRelated) {
                Text(changes.summary).foregroundStyle(supportingInk)
                Spacer(minLength: 0)
                if changes.presentation != .diff && !changes.diff.isEmpty {
                    Toggle(SettingsDeclaration.text("home-show-diff"), isOn: $showsDiff)
                        .toggleStyle(.checkbox)
                }
            }
            .macTextStyle(.callout)
            .fixedSize(horizontal: false, vertical: true)
        }
    }

    private var entries: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            ForEach(Array(changes.entries.enumerated()), id: \.offset) { index, entry in
                if index > 0 { Divider() }
                EntryChangeRow(entry: entry)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var actions: some View {
        HStack(spacing: DesignTokens.gapRelated) {
            Spacer()
            if store.busy { ProgressView().controlSize(.small) }
            Button(SettingsDeclaration.text("home-cancel")) { store.cancelReview(review) }
                .keyboardShortcut(.cancelAction)
                .focused($cancelFocused)
                .onAppear { cancelFocused = true }
            Button(changes.apply) { store.applyReview(review) }
                .primaryActionStyle()
                .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .disabled(store.busy)
    }
}

/// An entry's key, its badge, and each field that changes.
struct EntryChangeRow: View {
    let entry: EntryChange

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            HStack(spacing: DesignTokens.gapRelated) {
                ChangeBadge(kind: entry.change, label: label(entry.change))
                Text(entry.displayKey).macTextStyle(.body, monospaced: true)
            }
            if let title = entry.title {
                Text(title).foregroundStyle(supportingInk)
            }
            if !entry.fields.isEmpty {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: DesignTokens.gapRelated,
                     verticalSpacing: DesignTokens.gapTight) {
                    ForEach(entry.fields, id: \.self) { field in
                        GridRow {
                            Text(field.field).foregroundStyle(supportingInk)
                                .gridColumnAlignment(.trailing)
                            Text(field.comparison)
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

    private var lines: [Substring] { diff.split(separator: "\n", omittingEmptySubsequences: false) }

    var body: some View {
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
