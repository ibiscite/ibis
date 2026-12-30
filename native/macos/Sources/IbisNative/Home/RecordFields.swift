import SwiftUI

struct RecordFields: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var store: HomeStore
    let cancel: String
    @State private var destination: HomeLibraryOverview?
    @State private var form: RecordForm?
    @State private var values: [String: String] = [:]
    @State private var people: [Creator] = []
    @State private var loading = false
    @State private var error: String?
    @State private var attempted = false
    @FocusState private var focus: String?

    private struct Creator: Identifiable {
        let id = UUID()
        var role: RecordRole
        var organization = false
        var family = ""
        var given = ""
        var name = ""
        let problem: String?

        init(_ row: RecordCreator? = nil) {
            role = row?.person.role ?? .author
            problem = row?.problem
            switch row?.person.name {
            case let .person(family, given):
                self.family = family
                self.given = given
            case let .organization(name):
                organization = true
                self.name = name
            case nil: break
            }
        }

        var person: RecordPerson {
            RecordPerson(name: organization ? .organization(name: name) : .person(family: family, given: given),
                         role: role)
        }
    }

    var body: some View {
        VStack(alignment: .leading) {
            if let form {
                HStack {
                    Text(SettingsDeclaration.text("home-add-reference")).macTextStyle(.headline)
                    Spacer()
                    if let name = destination?.name { Text(name).lineLimit(1) }
                }
                Form {
                    Section {
                        if !form.types.isEmpty {
                            Picker(SettingsDeclaration.text("peek-type"), selection: Binding(get: { form.itemType }, set: { type in
                                let pending = draft(form, type: type)
                                Task { await load(pending) }
                            })) {
                                ForEach(form.types, id: \.id) { Text($0.label).tag($0.id) }
                            }
                        }
                        if let problem = form.problem { Text(problem).foregroundStyle(.red) }
                    }
                    if !form.roles.isEmpty { creators(form) }
                    fields(form, longer: false)
                    if form.fields.contains(where: { $0.visible && $0.control == .multiline }) {
                        fields(form, longer: true)
                    }
                }
                .formStyle(.grouped)
            } else if error == nil {
                ProgressView()
            }
            if let message = error ?? (attempted ? store.messages[.library] : nil) {
                Text(message).foregroundStyle(.red)
            }
            HStack {
                Spacer()
                Button(cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                if let form {
                    Button(SettingsDeclaration.text("picker-online-confirm-save")) {
                        attempted = true
                        error = nil
                        store.saveRecord(draft(form, type: form.itemType), library: destination?.destination) { result in
                            if let result { show(result) } else { dismiss() }
                        }
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
        }
        .padding()
        .frame(width: 540, height: min(680, (store.window?.contentLayoutRect.height ?? 592) - 32))
        .disabled(loading || store.busy)
        .interactiveDismissDisabled(loading || store.busy)
        .task { destination = store.overview; await load(nil) }
    }

    private func creators(_ form: RecordForm) -> some View {
        return Section(SettingsDeclaration.text("record-people")) {
            if !people.isEmpty {
                List {
                    ForEach($people) { $creator in
                        VStack(alignment: .leading) {
                            HStack {
                                Picker(SettingsDeclaration.text("record-role"), selection: $creator.role) {
                                    ForEach(form.roles, id: \.role) { Text($0.label).tag($0.role) }
                                }
                                Picker(SettingsDeclaration.text("peek-type"), selection: $creator.organization) {
                                    Text(SettingsDeclaration.text("record-person")).tag(false)
                                    Text(SettingsDeclaration.text("record-organization")).tag(true)
                                }
                                Menu {
                                    Button(SettingsDeclaration.text("record-up")) { move(creator.id, by: -1) }
                                        .disabled(people.first?.id == creator.id)
                                    Button(SettingsDeclaration.text("record-down")) { move(creator.id, by: 1) }
                                        .disabled(people.last?.id == creator.id)
                                    Button(SettingsDeclaration.text("session-remove"), role: .destructive) { people.removeAll { $0.id == creator.id } }
                                } label: {
                                    Image(systemName: "ellipsis.circle")
                                }
                                .accessibilityLabel(SettingsDeclaration.text("record-people"))
                                .fixedSize()
                            }
                            if creator.organization {
                                TextField(SettingsDeclaration.text("home-local-name"), text: $creator.name).focused($focus, equals: creator.id.uuidString)
                            } else {
                                HStack {
                                    TextField(SettingsDeclaration.text("record-family"), text: $creator.family).focused($focus, equals: creator.id.uuidString)
                                    TextField(SettingsDeclaration.text("record-given"), text: $creator.given)
                                }
                            }
                            if let problem = creator.problem { Text(problem).foregroundStyle(.red) }
                        }
                    }
                    .onMove { people.move(fromOffsets: $0, toOffset: $1) }
                }
                .frame(height: CGFloat(min(people.count, 3)) * 106)
            }
            Button(SettingsDeclaration.text("record-add-person")) {
                let person = Creator()
                people.append(person)
                focus = person.id.uuidString
            }
        }
    }

    private func move(_ id: UUID, by delta: Int) {
        guard let index = people.firstIndex(where: { $0.id == id }), people.indices.contains(index + delta) else { return }
        people.swapAt(index, index + delta)
    }

    private func fields(_ form: RecordForm, longer: Bool) -> some View {
        Section(longer ? SettingsDeclaration.text("record-longer") : SettingsDeclaration.text("picker-details")) {
            ForEach(form.fields.filter { $0.visible && ($0.control == .multiline) == longer }, id: \.id) { field in
                TextField(field.label, text: Binding(get: { values[field.id] ?? field.value }, set: { values[field.id] = $0 }), axis: longer ? .vertical : .horizontal)
                    .lineLimit(longer ? 3...10 : 1...1)
                    .focused($focus, equals: field.id)
                if let problem = field.problem { Text(problem).foregroundStyle(.red) }
            }
        }
    }

    private func draft(_ form: RecordForm, type: String) -> RecordDraft {
        RecordDraft(itemType: type, people: people.map(\.person),
                    values: form.fields.map { RecordValue(id: $0.id, value: values[$0.id] ?? $0.value) })
    }

    private func load(_ draft: RecordDraft?) async {
        loading = true
        defer { loading = false }
        do {
            let next = try await store.recordForm(draft: draft)
            try Task.checkCancellation()
            show(next)
        } catch {
            self.error = (error as? LocalizedError)?.errorDescription ?? PickerWords.text(.requestFailed)
        }
    }

    private func show(_ next: RecordForm) {
        error = nil
        let opening = form == nil
        form = next
        people = next.people.map { Creator($0) }
        values = Dictionary(uniqueKeysWithValues: next.fields.map { ($0.id, $0.value) })
        focus = people.first { $0.problem != nil }?.id.uuidString ?? next.fields.first { $0.problem != nil }?.id
            ?? (opening ? next.fields.first(where: \.visible)?.id : nil)
    }
}
