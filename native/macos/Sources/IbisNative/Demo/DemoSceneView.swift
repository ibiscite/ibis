import AppKit
import SwiftUI

/// A real check or pack preview driven from the Demo's own profile and manuscript.
struct DemoSceneView: View {
    @ObservedObject var session: DemoSession
    let tab: DemoTab
    let scale: CGFloat
    let stageTop: CGFloat
    @Environment(\.accessibilityReduceMotion) private var reduceMotion
    @State private var run = 0
    @State private var running = false
    @State private var failure: String?

    var body: some View {
        GeometryReader { geometry in
            let margin = MacLayout.formInset
            let gap = MacLayout.windowInset
            let column = DemoMetrics.tourWidth * scale
            let room = max(0, geometry.size.width - margin * 2)
            let beside = room >= column * 2 + gap
            let width = min(room, beside ? column * 2 + gap : DemoMetrics.pageWidth * scale)
            ScrollView {
                Group {
                    if beside {
                        HStack(alignment: .top, spacing: gap) {
                            draft.frame(width: column)
                            outcome.frame(width: column, alignment: .leading)
                        }
                    } else {
                        VStack(alignment: .leading, spacing: gap) {
                            draft
                            outcome
                        }
                    }
                }
                .frame(width: width, alignment: .topLeading)
                .padding(.horizontal, margin)
                .padding(.top, max(stageTop, margin))
                .padding(.bottom, margin)
                .frame(maxWidth: .infinity)
            }
        }
        .background(.background)
        .onChange(of: session.sceneResults[tab.id]) { _, job in
            if case let .report(report)? = job?.result {
                NSAccessibility.post(element: NSApp as Any, notification: .announcementRequested, userInfo: [
                    .announcement: report.message, .priority: NSAccessibilityPriorityLevel.medium.rawValue
                ])
            }
        }
        .task(id: run) {
            guard run > 0 else { return }
            running = true
            failure = nil
            defer { running = false }
            do {
                _ = try await session.runScene(tab)
            } catch where !Task.isCancelled {
                failure = PickerWords.text(.requestFailed)
            } catch {}
        }
    }

    private var draft: some View {
        VStack(alignment: .leading, spacing: MacLayout.windowInset) {
            if let text = session.manuscript(tab) {
                Text(text).macTextStyle(.body, monospaced: true).textSelection(.enabled)
                    .padding(MacLayout.windowInset)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(.background.secondary, in: .rect(cornerRadius: MacLayout.columnGap))
            }
            if let action = tab.action {
                HStack {
                    Button { run += 1 } label: {
                        Text(SettingsDeclaration.text(action)).macTextStyle(.callout).fontWeight(.semibold)
                    }
                    .controlSize(.large)
                    .buttonStyle(.bordered)
                    .disabled(running)
                    if running { ProgressView().controlSize(.small) }
                }
            }
            if let failure { Text(failure).foregroundStyle(settingsSupportingInk) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private var outcome: some View {
        ZStack(alignment: .topLeading) {
            if let job = session.sceneResults[tab.id] {
                VStack(alignment: .leading, spacing: MacLayout.columnGap) {
                    if case let .report(report) = job.result {
                        Text(report.message)
                            .macTextStyle(.title3).fontWeight(.semibold)
                            .accessibilityAddTraits(.isHeader)
                        VStack(alignment: .leading, spacing: MacLayout.spacing) {
                            ForEach(Array(report.findings.enumerated()), id: \.offset) { _, finding in
                                Label(finding.text, systemImage: "exclamationmark.circle")
                            }
                            ForEach(report.files, id: \.self) { file in Label(file, systemImage: "doc") }
                        }
                    } else {
                        Text(job.status).foregroundStyle(settingsSupportingInk)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .transition(.opacity)
            }
        }
        .animation(reduceMotion ? nil : .easeOut(duration: 0.2), value: session.sceneResults[tab.id] != nil)
    }
}
