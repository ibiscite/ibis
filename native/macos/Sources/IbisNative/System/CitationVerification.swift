import AppKit
import CIbisNative
import SwiftUI

@MainActor
final class CitationVerification: ObservableObject {
    private let text: String
    private let file: String?
    private let actions: MacSystemActions
    @Published private(set) var review: CitationReview?
    @Published private(set) var problem: String?
    @Published private(set) var fixed: Set<Int> = []
    @Published private(set) var added: Set<String> = []
    @Published private(set) var adding = false

    init(text: String, file: String?, actions: MacSystemActions) {
        self.text = text
        self.file = file
        self.actions = actions
    }

    func load() async {
        guard review == nil else { return }
        do {
            let result = try await actions.verification(text, file: file)
            if !Task.isCancelled { review = result }
        } catch {
            if !Task.isCancelled { problem = pickerError(error) }
        }
    }

    func fix(_ index: Int) { fixed.insert(index) }

    private var corrections: Set<CitationCorrection> {
        guard let review else { return [] }
        return Set(fixed.flatMap { review.rows[$0].fix })
    }

    var copyTitle: String {
        let count = corrections.count
        return count == 0 ? PickerWords.text(.verifyCopyOriginal)
            : PickerWords.text(.verifyCopyCorrected, count.formatted(.number.locale(PickerWords.locale)))
    }

    func add(_ identifier: String) {
        guard let library = review?.library, !adding else { return }
        adding = true
        problem = nil
        Task {
            defer { adding = false }
            do {
                try await actions.changeReference(.addVerifiedCitation(file: file, identifier: identifier, library: library))
                added.insert(identifier)
            } catch { problem = pickerError(error) }
        }
    }

    func copy() -> Bool {
        guard review != nil else { return false }
        let copied = Self.corrected(text, using: corrections).map { corrected in
            withUtf8(corrected) { ibis_native_copy_text($0) }
        } ?? false
        problem = copied ? nil : PickerWords.text(.requestFailed)
        return copied
    }

    /// The engine uses UTF-8 spans. Apply them from the end so earlier spans stay valid.
    static func corrected(_ text: String, using corrections: Set<CitationCorrection>) -> String? {
        var bytes = Array(text.utf8)
        var limit = bytes.count
        for edit in corrections.sorted(by: { $0.start > $1.start }) {
            guard edit.start <= edit.end, edit.end <= limit else { return nil }
            bytes.replaceSubrange(Int(edit.start)..<Int(edit.end), with: edit.text.utf8)
            limit = Int(edit.start)
        }
        return String(bytes: bytes, encoding: .utf8)
    }
}

struct CitationVerificationView: View {
    @ObservedObject var model: CitationVerification
    let maxHeight: CGFloat
    let close: () -> Void
    @Environment(\.pickerLayout) private var scale
    @State private var copied = false

    var body: some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            HStack {
                Text(PickerWords.text(.verifyCitations)).macTextStyle(.headline)
                Spacer()
                RowButton(symbol: "xmark", label: .closeWindow, perform: close)
            }
            if let review = model.review {
                if !review.rows.isEmpty {
                    ScrollView {
                        LazyVStack(alignment: .leading, spacing: 0) {
                            ForEach(Array(review.rows.enumerated()), id: \.offset) { index, row in
                                if index > 0 { Divider() }
                                citation(row, index: index)
                            }
                        }
                    }
                    .frame(height: min(CGFloat(review.rows.count) * 59, max(45, maxHeight - 124)))
                }
                if let message = review.message {
                    Text(message).macTextStyle(.subheadline).foregroundStyle(.secondary)
                }
                if let problem = model.problem {
                    Text(problem).macTextStyle(.subheadline).foregroundStyle(.secondary)
                }
                if !review.rows.isEmpty {
                    HStack {
                        Spacer()
                        Button(copied ? PickerWords.text(.verifyCopied) : model.copyTitle) {
                            copied = model.copy()
                        }
                        .buttonStyle(.borderedProminent)
                        .keyboardShortcut(.defaultAction)
                        .anchor(.systemButton, if: ReviewState.requested != nil)
                    }
                }
            } else if let problem = model.problem {
                Text(problem).macTextStyle(.subheadline)
            } else {
                ProgressView().controlSize(.small).frame(maxWidth: .infinity)
            }
        }
        .padding(scale.inset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .task { await model.load() }
    }

    private func citation(_ row: CitationReviewRow, index: Int) -> some View {
        let fixed = model.fixed.contains(index)
        let added = row.identifier.map { model.added.contains($0) } == true
        let label = fixed ? PickerWords.text(.verifyFixed) : added ? PickerWords.text(.verifyAdded) : row.label
        let statusSymbol: String = switch row.status {
        case .inLibrary: "checkmark.circle"
        case .mismatch: "exclamationmark.circle"
        case .foundOnline: "globe"
        case .notFound: "questionmark.circle"
        }
        return HStack(spacing: scale.spacing) {
            Image(systemName: fixed || added ? "checkmark.circle" : statusSymbol)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(row.citation).macTextStyle(.body).lineLimit(2)
                Text([label, fixed ? "" : row.detail].filter { !$0.isEmpty }.joined(separator: " · "))
                    .macTextStyle(.caption).foregroundStyle(.secondary).lineLimit(1)
                    .help(row.detail)
            }
            Spacer(minLength: 0)
            if !fixed && !row.fix.isEmpty {
                Button(PickerWords.text(.verifyFix)) { model.fix(index); copied = false }
                    .anchor(.recoveryAction("\(index)-fix"), if: ReviewState.requested != nil)
            }
            if !added, let identifier = row.identifier {
                Button(PickerWords.text(.verifyAdd)) { model.add(identifier) }
                    .disabled(model.adding || model.review?.library == nil)
                    .anchor(.recoveryAction("\(index)-add"), if: ReviewState.requested != nil)
            }
        }
        .controlSize(.small)
        .padding(.vertical, scale.tightSpacing)
        .frame(minHeight: 58, alignment: .center)
    }
}
