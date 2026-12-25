import AppKit
import SwiftUI

/// The words Review Changes shows; the engine owns them.
struct ReviewChangesWords {
    let title: String
    let showDiff: String
    let added: String
    let removed: String
    let changed: String
    let moved: String
    let cancel: String

    init(_ words: HomeWords) {
        title = words.reviewChanges
        showDiff = words.showDiff
        added = words.changeAdded
        removed = words.changeRemoved
        changed = words.changeChanged
        moved = words.changeMoved
        cancel = words.cancel
    }

    func label(_ kind: EntryChangeKind) -> String {
        switch kind {
        case .added: added
        case .removed: removed
        case .changed: changed
        case .moved: moved
        }
    }
}

/// One view for every add, edit or delete to a library: a summary line, each
/// entry with its badge, field-level before → after, the unified diff on
/// request, and a footer whose button names the change.
struct ReviewChangesView: View {
    @ObservedObject var store: HomeStore
    let review: HomeStore.ChangeReview
    let words: ReviewChangesWords
    @State private var showsDiff = false

    @FocusState private var cancelFocused: Bool
    private var changes: ChangeSet { review.changes }

    var body: some View {
        switch changes.presentation {
        case .batch:
            VStack(alignment: .leading, spacing: DesignTokens.gapSection) {
                Text(words.title).macTextStyle(.headline).accessibilityAddTraits(.isHeader)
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
            VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
                header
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
        HStack {
            VStack(alignment: .leading) {
                // The end of a path names the file, so a long one loses its middle.
                Text(changes.file)
                    .fontWeight(.medium)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .help(changes.file)
                Text(changes.summary).foregroundStyle(supportingInk)
            }
            Spacer()
            if changes.presentation != .diff && !changes.diff.isEmpty {
                // A form would spread a labelled switch across the row.
                Text(words.showDiff).accessibilityHidden(true)
                BareSwitch(words.showDiff, isOn: $showsDiff).controlSize(.small)
            }
        }
    }

    private var entries: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapRelated) {
            ForEach(Array(changes.entries.enumerated()), id: \.offset) { index, entry in
                if index > 0 { Divider() }
                EntryChangeRow(entry: entry, words: words)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var actions: some View {
        HStack(spacing: DesignTokens.gapRelated) {
            Spacer()
            if store.busy { ProgressView().controlSize(.small) }
            Button(words.cancel) { store.cancelReview(review) }
                .keyboardShortcut(.cancelAction)
                .focused($cancelFocused)
                .onAppear { cancelFocused = true }
            Button(changes.apply) { store.applyReview(review) }
                .buttonStyle(.borderedProminent)
                .anchor(.systemButton, if: ReviewState.requested != nil)
        }
        .disabled(store.busy)
    }
}

/// An entry's key, its badge, and each field that changes.
struct EntryChangeRow: View {
    let entry: EntryChange
    let words: ReviewChangesWords

    var body: some View {
        VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
            HStack(spacing: DesignTokens.gapRelated) {
                ChangeBadge(kind: entry.change, label: words.label(entry.change))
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
                            Text(field.field).foregroundStyle(.primary)
                                .gridColumnAlignment(.trailing)
                            Text(field.comparison)
                        }
                        .macTextStyle(.subheadline)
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
            LazyVStack(alignment: .leading, spacing: 0) {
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
