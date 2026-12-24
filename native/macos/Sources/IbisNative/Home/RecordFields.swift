import SwiftUI

struct RecordFields: View {
    @Environment(\.dismiss) private var dismiss
    @ObservedObject var store: HomeStore
    let item: ItemRef?
    let cancel: String
    @State private var form: RecordForm?
    @State private var values: [String: String] = [:]
    @State private var people: [Creator] = []
    @State private var loading = false
    @State private var error: String?
    @State private var attempted = false
    @FocusState private var focus: String?

    private struct Creator: Identifiable {
        let id = UUID()
        let origin: UInt64?
        var role: RecordRole
        var organization = false
        var family = ""
        var given = ""
        var name = ""
        let problem: String?

        init(_ row: RecordCreator? = nil) {
            origin = row?.person.origin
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
                         origin: origin, role: role)
        }
    }

    var body: some View {
        VStack(alignment: .leading) {
            if let form {
                Text(form.words.heading).font(.headline)
                Form {
                    Section {
                        if !form.types.isEmpty {
                            Picker(form.words.kind, selection: Binding(get: { form.itemType }, set: { type in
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
                    if let kept = form.kept { Text(kept).foregroundStyle(.secondary) }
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
                    Button(form.words.save) {
                        attempted = true
                        error = nil
                        store.saveRecord(draft(form, type: form.itemType)) { result in
                            if let result { show(result) } else { dismiss() }
                        }
                    }
                    .keyboardShortcut(.defaultAction)
                }
            }
        }
        .padding()
        .frame(minWidth: 540, minHeight: 560, idealHeight: 680)
        .disabled(loading || store.busy)
        .interactiveDismissDisabled(loading || store.busy)
        .task { await load(nil) }
    }

    private func creators(_ form: RecordForm) -> some View {
        let words = form.words
        return Section(words.people) {
            if !people.isEmpty {
                List {
                    ForEach($people) { $creator in
                        VStack(alignment: .leading) {
                            HStack {
                                Picker(words.role, selection: $creator.role) {
                                    ForEach(form.roles, id: \.role) { Text($0.label).tag($0.role) }
                                }
                                Picker(words.kind, selection: $creator.organization) {
                                    Text(words.person).tag(false)
                                    Text(words.organization).tag(true)
                                }
                                Menu {
                                    Button(words.up) { move(creator.id, by: -1) }
                                        .disabled(people.first?.id == creator.id)
                                    Button(words.down) { move(creator.id, by: 1) }
                                        .disabled(people.last?.id == creator.id)
                                    Button(words.remove, role: .destructive) { people.removeAll { $0.id == creator.id } }
                                } label: {
                                    Image(systemName: "ellipsis.circle")
                                }
                                .accessibilityLabel(words.people)
                                .fixedSize()
                            }
                            if creator.organization {
                                TextField(words.name, text: $creator.name).focused($focus, equals: creator.id.uuidString)
                            } else {
                                HStack {
                                    TextField(words.family, text: $creator.family).focused($focus, equals: creator.id.uuidString)
                                    TextField(words.given, text: $creator.given)
                                }
                            }
                            if let problem = creator.problem { Text(problem).foregroundStyle(.red) }
                        }
                    }
                    .onMove { people.move(fromOffsets: $0, toOffset: $1) }
                }
                .frame(height: CGFloat(min(people.count, 3)) * 106)
            }
            Button(words.addPerson) {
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
        Section(longer ? form.words.longer : form.words.details) {
            ForEach(form.fields.filter { $0.visible && ($0.control == .multiline) == longer }, id: \.id) { field in
                TextField(field.label, text: Binding(get: { values[field.id] ?? field.value }, set: { values[field.id] = $0 }), axis: longer ? .vertical : .horizontal)
                    .lineLimit(longer ? 3...10 : 1...1)
                    .focused($focus, equals: field.id)
                if let problem = field.problem { Text(problem).foregroundStyle(.red) }
            }
        }
    }

    private func draft(_ form: RecordForm, type: String) -> RecordDraft {
        RecordDraft(itemType: type, original: form.original, people: people.map(\.person),
                    values: form.fields.map { RecordValue(id: $0.id, value: values[$0.id] ?? $0.value) })
    }

    private func load(_ draft: RecordDraft?) async {
        loading = true
        defer { loading = false }
        do {
            let next = try await store.recordForm(item: draft == nil ? item : nil, draft: draft)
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
