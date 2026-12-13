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
    let changes: ChangeSet
    let words: ReviewChangesWords
    let busy: Bool
    let apply: () -> Void
    let cancel: () -> Void
    @State private var showsDiff = false

    /// The title and summary, with the diff switch at the trailing edge.
    private var header: some View {
        HStack {
            VStack(alignment: .leading) {
                Text(words.title).macTextStyle(.headline).accessibilityAddTraits(.isHeader)
                Text(changes.summary).fontWeight(.regular).foregroundStyle(supportingInk)
            }
            Spacer()
            Toggle(words.showDiff, isOn: $showsDiff)
                .toggleStyle(.switch)
                .fontWeight(.regular)
                .disabled(changes.diff.isEmpty)
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            // In the form the title lines up with the rows below it.
            if showsDiff {
                header.padding([.horizontal, .top])
                UnifiedDiffView(diff: changes.diff)
            } else {
                Form {
                    Section {
                        ForEach(changes.entries, id: \.self) { EntryChangeRow(entry: $0, words: words) }
                    } header: {
                        header
                    }
                }
                .formStyle(.grouped)
            }
            HStack(spacing: DesignTokens.gapRelated) {
                Spacer()
                if busy { ProgressView().controlSize(.small) }
                Button(words.cancel, action: cancel).keyboardShortcut(.cancelAction)
                Button(changes.apply, action: apply)
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(busy || changes.diff.isEmpty)
                    .anchor(.systemButton, if: ReviewState.requested != nil)
            }
            .padding([.horizontal, .bottom])
        }
        .frame(minWidth: MacLayout.sheetSize.width, idealWidth: MacLayout.sheetSize.width,
               minHeight: fittedHeight, idealHeight: fittedHeight, maxHeight: MacLayout.sheetSize.height)
    }

    /// Sized to the batch: one change gets a short sheet, a long list stops at the usual sheet
    /// height and scrolls. The diff always gets the full height.
    private var fittedHeight: CGFloat {
        guard !showsDiff else { return MacLayout.sheetSize.height }
        let chrome: CGFloat = 150, row: CGFloat = 56
        return min(MacLayout.sheetSize.height, chrome + CGFloat(changes.entries.count) * row)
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
                Text(entry.key).macTextStyle(.body, monospaced: true)
                if let next = entry.newKey {
                    Image(systemName: "arrow.right").foregroundStyle(.secondary).accessibilityHidden(true)
                    Text(next).macTextStyle(.body, monospaced: true)
                }
            }
            if let title = entry.title {
                Text(title).foregroundStyle(supportingInk).lineLimit(1)
            }
            if entry.change != .removed, !entry.fields.isEmpty {
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: DesignTokens.gapRelated,
                     verticalSpacing: DesignTokens.gapTight) {
                    ForEach(entry.fields, id: \.self) { field in
                        GridRow {
                            Text(field.field).foregroundStyle(.primary)
                                .gridColumnAlignment(.trailing)
                            if entry.change == .added {
                                Text(field.after ?? "").gridCellColumns(3)
                            } else {
                                Text(field.before ?? "").strikethrough(field.before != nil)
                                    .foregroundStyle(.primary)
                                Image(systemName: "arrow.right").foregroundStyle(.secondary).accessibilityHidden(true)
                                Text(field.after ?? "")
                            }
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
