import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct SettingsProjects: View {
    @ObservedObject var model: SettingsModel
    @State private var editing = false
    @State private var existing: SettingsProject?
    @State private var name = ""
    @State private var format: SettingsCatalogueOption?
    @State private var bibliography: URL?
    @State private var clearBibliography = false
    @State private var appends = true

    var body: some View {
        Section {
            ForEach(model.saved?.projects ?? [], id: \.name) { project in
                SettingsDisclosure(action: { edit(project) }) {
                    Text(project.name)
                    if let format = project.format {
                        Text([format.label, project.bibliography].compactMap { $0 }.joined(separator: " · "))
                            .foregroundStyle(.secondary)
                    }
                }
                if project.bibliography != nil {
                    Toggle(text("settings-project-append"), isOn: Binding(
                        get: { model.saved?.projects?.first { $0.name == project.name }?.allowAppend ?? false },
                        set: { model.apply(.setProjectAppend(enabled: $0, name: project.name)) }
                    ))
                    .accessibilityIdentifier("append-\(project.name)")
                }
            }
            Button(text("settings-project-add")) { edit(nil) }
        }
        if editing {
            Section {
                TextField(text("settings-project-name"), text: $name)
                CitationFormatChoice(label: text("settings-project-format"), prompt: PickerWords.text(.searchFormats),
                                     defaultLabel: nil, selection: $format) { query in
                    try await model.engine.citationFormats(matching: query, includingKeys: true)
                }
                LabeledContent(text("settings-project-bibliography")) {
                    if let filename = bibliography?.lastPathComponent ?? (clearBibliography ? nil : existing?.bibliography) {
                        Text(filename)
                        Button(text("settings-project-clear-bibliography")) {
                            bibliography = nil
                            clearBibliography = true
                        }
                    }
                    Button(text("settings-project-choose-bibliography"), action: chooseBibliography)
                }
                if bibliography != nil || (!clearBibliography && existing?.bibliography != nil) {
                    Toggle(text("settings-project-append-bibliography"), isOn: $appends)
                }
                HStack {
                    Button(text("settings-project-save")) { save() }
                        .buttonStyle(.borderedProminent)
                        .disabled(name.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || format == nil)
                    Button(text("settings-cancel")) { editing = false }
                    if let existing {
                        Spacer()
                        Button(text("settings-project-remove"), role: .destructive) {
                            model.apply(.removeProject(name: existing.name)) { editing = false }
                        }
                    }
                }
            }
        }
    }

    private func edit(_ project: SettingsProject?) {
        existing = project
        name = project?.name ?? ""
        format = project?.format
        bibliography = nil
        clearBibliography = false
        appends = project?.bibliography == nil || project?.appendToBibliography == true
        editing = true
    }

    private func save() {
        guard let format else { return }
        model.apply(.saveProject(appendToBibliography: appends, bibliography: bibliography?.path, clearBibliography: clearBibliography,
                                 existing: existing?.name, format: format.id,
                                 name: name.trimmingCharacters(in: .whitespacesAndNewlines))) {
            editing = false
        }
    }

    private func chooseBibliography() {
        guard let window = NSApp.keyWindow else { return }
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [UTType(filenameExtension: "bib", conformingTo: .data) ?? .data]
        panel.beginSheetModal(for: window) { response in
            if response == .OK {
                bibliography = panel.url
                clearBibliography = false
            }
        }
    }

    private func text(_ id: String) -> String { SettingsDeclaration.text(id) }
}
