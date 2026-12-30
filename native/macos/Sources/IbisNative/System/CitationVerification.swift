import AppKit
import CIbisNative
import SwiftUI

@MainActor
final class CitationVerification: ObservableObject {
    private let text: String
    private let file: String?
    private let actions: MacSystemActions
    let localSelection: Bool
    @Published private(set) var review: CitationReview?
    @Published private(set) var problem: String?
    @Published private(set) var copied = false
    @Published private(set) var busy = false

    init(text: String, file: String?, actions: MacSystemActions, localSelection: Bool = false) {
        self.localSelection = localSelection
        self.text = text
        self.file = file
        self.actions = actions
    }

    func load() async {
        guard review == nil else { return }
        do {
            let result = try await actions.verification(text, file: file, localSelection: localSelection)
            if !Task.isCancelled { review = result }
        } catch {
            if !Task.isCancelled { problem = pickerError(error) }
        }
    }

    func fix(_ index: Int) async {
        guard let review, !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let result = try await actions.call(.fixCitation(index: UInt64(index), review: review, text: text))
            guard case let .citationReview(updated) = result else { throw LinkError.invalidFrame }
            self.review = updated
            copied = false
            problem = nil
        } catch { problem = pickerError(error) }
    }

    func add(_ index: Int) async {
        guard let review, review.library != nil, !busy else { return }
        busy = true
        defer { busy = false }
        do {
            let result = try await actions.changeReference(.addVerifiedCitation(
                file: file, index: UInt64(index), language: PickerWords.language, review: review
            ))
            guard let updated = result.review else { throw LinkError.invalidFrame }
            self.review = updated
            problem = nil
        } catch { problem = pickerError(error) }
    }

    func copy() {
        guard let review, !busy else { return }
        copied = withUtf8(review.copy.text) { ibis_native_copy_text($0) }
        problem = copied ? nil : PickerWords.text(.requestFailed)
    }
}

struct CitationVerificationView: View {
    @ObservedObject var model: CitationVerification
    let maxHeight: CGFloat
    let close: () -> Void
    @Environment(\.pickerLayout) private var scale

    var body: some View {
        VStack(alignment: .leading, spacing: scale.spacing) {
            HStack {
                Text(PickerWords.text(model.localSelection ? .checkCopiedCitation : .verifyCitations))
                    .macTextStyle(.headline)
                Spacer()
                RowButton(symbol: "xmark", label: .dismissSuggestion, perform: close)
            }
            if let review = model.review {
                if !review.rows.isEmpty {
                    ScrollView {
                        SteadyStack(count: review.rows.count, spacing: 0) {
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
                if !model.localSelection, !review.rows.isEmpty {
                    HStack {
                        Spacer()
                        Button(model.copied ? PickerWords.text(.verifyCopied) : review.copy.label) { model.copy() }
                            .disabled(model.busy)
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
        .buttonBorderShape(.capsule)
        .padding(scale.inset)
        .frame(maxWidth: .infinity, alignment: .leading)
        .task { await model.load() }
    }

    private func citation(_ row: CitationReviewRow, index: Int) -> some View {
        let statusSymbol: String = switch row.status {
        case .inLibrary: "checkmark.circle"
        case .mismatch: "exclamationmark.circle"
        case .foundOnline: "globe"
        case .notFound: "questionmark.circle"
        }
        return HStack(spacing: scale.spacing) {
            Image(systemName: row.fixed ? "checkmark.circle" : statusSymbol)
                .foregroundStyle(.secondary)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: DesignTokens.gapTight) {
                Text(row.citation).macTextStyle(.body).lineLimit(2)
                Text([row.label, row.detail].filter { !$0.isEmpty }.joined(separator: " · "))
                    .macTextStyle(.caption).foregroundStyle(.secondary).lineLimit(1)
                    .help(row.detail)
            }
            Spacer(minLength: 0)
            if !row.fixed && !row.fix.isEmpty {
                Button(PickerWords.text(.verifyFix)) { Task { await model.fix(index) } }
                    .disabled(model.busy)
                    .anchor(.recoveryAction("\(index)-fix"), if: ReviewState.requested != nil)
            }
            if row.identifier != nil {
                Button(PickerWords.text(.verifyAdd)) { Task { await model.add(index) } }
                    .disabled(model.busy || model.review?.library == nil)
                    .anchor(.recoveryAction("\(index)-add"), if: ReviewState.requested != nil)
            }
        }
        .controlSize(.small)
        .padding(.vertical, scale.tightSpacing)
        .frame(minHeight: 58, alignment: .center)
    }
}
