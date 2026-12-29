import SwiftUI

/// A Project page's names list (#1599): one row per group of names. A row
/// shows Unused when no document refers to it, its merged
/// names with Separate, the names apart from it that hold one
/// of its wordings with Merge, Rename, Same as…, and Forget,
/// which asks first. The names are the Vault's table's (#1642).
struct ProjectNamesList: View {
    let names: NamesListModel
    /// All rows: Same as… shows where one has others of its category.
    let rows: [NameRow]
    /// The rows matching the search, read once by the page.
    let groups: [(Category, [NameRow])]

    var body: some View {
        ForEach(groups, id: \.0) { category, rows in
            Section(category.label) {
                ForEach(rows) { row in
                    ProjectNameRowView(row: row, refusal: names.refusals[row.id]) {
                        names.act(on: row, $0)
                    }
                    .contextMenu { menu(row) }
                    .swipeActions { menu(row) }
                }
            }
        }
    }

    @ViewBuilder
    private func menu(_ row: NameRow) -> some View {
        Button("Rename…", systemImage: "pencil") {
            names.renaming = row
        }
        if rows.contains(where: row.mayBe) {
            Button("Same as…", systemImage: "link") {
                names.joining = row
            }
        }
        // The group as it shows now: Forget erases it, or nothing when
        // another window changed it before the answer (ADR 0130).
        Button("Forget identity…", systemImage: "trash", role: .destructive) {
            names.forgetting = row
        }
    }
}

/// The names list's state on a Project's page: its rows, the refusal
/// under each, and the Rename, Same as… and Forget asked.
@MainActor
@Observable
final class NamesListModel {
    let library: LibraryModel
    let projectID: ProjectID
    /// What the last action on a row refused, shown under that row.
    var refusals: [String: NameRefusal] = [:]
    /// An action refused because its group changed meanwhile, shown on the
    /// page: the row it was for may be merged, forgotten or gone since
    /// (ADR 0130).
    var changedMeanwhile = false
    var renaming: NameRow?
    /// The group that Same as… asks about, as it showed when asked.
    var joining: NameRow?
    /// The group Forget asks about, as it showed when asked.
    var forgetting: NameRow?

    init(library: LibraryModel, projectID: ProjectID) {
        self.library = library
        self.projectID = projectID
    }

    /// The rows, read once for the page: `.failure` when reading the
    /// names failed, which the page shows in place of the list.
    func read() -> Result<[NameRow], NameRefusal> {
        library.nameRows(of: projectID)
    }

    /// The names read again as stored, when the list shows.
    func reload() {
        library.reloadNames(of: projectID)
    }

    func act(on row: NameRow, _ action: ProjectNameRowView.Action) {
        switch action {
        case .merge(let other):
            merge(row, with: other.names)
        case .separate(let member):
            act(on: row.id) { try $0.separate(member.id, seen: row.names) }
        case .changeCategory(let category):
            act(on: row.id) { try $0.setCategory(row.name.id, to: category, seen: row.names) }
        }
    }

    /// `row` and the group `other` are one from now on, as Separate undoes.
    func merge(_ row: NameRow, with other: [NameView]) {
        act(on: row.id) { try $0.merge(row.name.id, into: other[0].id, seen: row.names + other) }
    }

    /// What Rename would make of `label`, for the user to see before.
    func renamed(_ row: NameRow, to label: String) -> Result<String, NameRefusal>? {
        let label = label.trimmingCharacters(in: .whitespaces)
        guard !label.isEmpty, label != row.name.alias.aliasLabel else { return nil }
        do {
            return .success(try library.names(of: projectID).renamed(row.name.id, to: label))
        } catch let refusal as NameRefusal {
            return .failure(refusal)
        } catch {
            return nil
        }
    }

    /// Rename's Save: `label` stands before the name's number.
    func rename(_ row: NameRow, to label: String) {
        let label = label.trimmingCharacters(in: .whitespaces)
        act(on: row.id) { try $0.rename(row.name.id, to: label, seen: row.names) }
    }

    func forget() {
        guard let row = forgetting else { return }
        act(on: row.id) { try $0.forget(row.name.id, seen: row.names) }
    }

    /// A refusal stays under its row until an action is done: then every
    /// refusal may be out of date, and they all go.
    private func act(on row: String, _ action: (any ProjectNames) throws -> Void) {
        if let refusal = library.changeNames(of: projectID, action) {
            if refusal == .changed {
                changedMeanwhile = true
            } else {
                refusals[row] = refusal
            }
        } else {
            refusals = [:]
            Haptics.decision()
        }
    }
}

/// A name's Rename: a sheet, as an alert can't say what the label becomes
/// while it is typed.
private struct RenameNameSheet: View {
    let names: NamesListModel
    let row: NameRow
    @State private var label: String
    @State private var tried = false
    @FocusState private var focused: Bool
    @Environment(\.dismiss) private var dismiss

    init(names: NamesListModel, row: NameRow) {
        self.names = names
        self.row = row
        _label = State(initialValue: row.name.alias.aliasLabel)
    }

    var body: some View {
        let says = names.renamed(row, to: label)
        NavigationStack {
            Form {
                Section {
                    TextField("New alias", text: $label)
                        .font(Typography.alias)
                        .textInputAutocapitalization(.characters)
                        .autocorrectionDisabled()
                        .focused($focused)
                        .submitLabel(.done)
                        .onSubmit(save)
                        .onChange(of: label) { tried = false }
                        .accessibilityIdentifier("project-name-new-alias")
                } header: {
                    Text(row.title)
                        .textCase(nil)
                } footer: {
                    if let says { RenamedLine(says: says, tried: tried) }
                }
            }
            .navigationTitle("Rename")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Save", action: save)
                        .disabled(label.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
        .presentationDetents([.medium, .large])
        .onAppear { focused = true }
    }

    private func save() {
        switch names.renamed(row, to: label) {
        case .failure: tried = true
        case .success:
            names.rename(row, to: label)
            dismiss()
        case nil: dismiss()
        }
    }
}

/// Same as…: the Project's other names of the category, searchable. The one
/// chosen and `row` are one.
private struct SameAsNameSheet: View {
    let names: NamesListModel
    let row: NameRow
    /// As they showed when asked: one that changed since is refused.
    let others: Result<[NameRow], NameRefusal>
    @State private var query = ""
    @Environment(\.dismiss) private var dismiss

    init(names: NamesListModel, row: NameRow) {
        self.names = names
        self.row = row
        others = names.read().map(row.others(in:))
    }

    var body: some View {
        let found = ((try? others.get()) ?? []).filter { $0.found(by: query) }
        NavigationStack {
            List {
                if !found.isEmpty {
                    Section {
                        ForEach(found, content: choice)
                    } header: {
                        Text("Both names use one alias throughout this Project.")
                            .textCase(nil)
                    }
                }
            }
            .overlay {
                if case .failure(let refusal) = others {
                    ContentUnavailableView(
                        "Names couldn't be read",
                        systemImage: "exclamationmark.triangle",
                        description: Text(refusal.readMessage))
                } else if found.isEmpty {
                    ContentUnavailableView.search(text: query)
                }
            }
            .searchable(text: $query, prompt: Text("Names and aliases"))
            .navigationTitle("Same as…")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .principal) {
                    VStack(spacing: 0) {
                        Text("Same as…").font(.headline)
                        Text(row.title).font(Typography.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            }
        }
        .presentationDetents([.medium, .large])
    }

    private func choice(_ other: NameRow) -> some View {
        Button {
            dismiss()
            names.merge(row, with: other.names)
        } label: {
            VStack(alignment: .leading, spacing: Space.xxs) {
                Text(other.title)
                AliasTag(alias: other.name.alias, category: other.name.category)
            }
        }
        .foregroundStyle(.primary)
        .accessibilityIdentifier("project-name-same-as")
    }
}

/// Forget's question, and the sheets of Rename and Same as…, once on the
/// page, not per row.
struct NamesListDialogs: ViewModifier {
    @Bindable var names: NamesListModel

    func body(content: Content) -> some View {
        content
            .sheet(item: $names.renaming) { RenameNameSheet(names: names, row: $0) }
            .sheet(item: $names.joining) { SameAsNameSheet(names: names, row: $0) }
            .confirmationDialog(
                names.forgetting.map(Self.forgetQuestion) ?? "",
                isPresented: present($names.forgetting), titleVisibility: .visible
            ) {
                Button("Forget Identity", role: .destructive) { names.forget() }
            } message: {
                Text(names.forgetting.map(Self.forgetDetail) ?? "")
            }
            .alert(NameRefusal.changed.message, isPresented: $names.changedMeanwhile) {
                Button("OK", role: .cancel) {}
            }
    }

    /// Forget's question, naming the group's alias and each merged
    /// name's, as the desktop's does.
    static func forgetQuestion(_ row: NameRow) -> String {
        let quoted = row.names.map { "“\($0.alias)”" }
        guard let last = quoted.last, quoted.count > 1 else {
            return String(localized: "Forget identity \(quoted.first ?? "")?")
        }
        let rest = quoted.dropLast().joined(separator: ", ")
        return String(localized: "Forget identities \(rest) and \(last)?")
    }

    /// Forget's detail: a merged name shows as itself once forgotten, so
    /// the text of a group changes.
    static func forgetDetail(_ row: NameRow) -> String {
        row.members.isEmpty
            ? String(localized: "mdoc permanently forgets this identity's originals in this Project. In document text, its alias stays. A document outside this Project keeps them and brings them back when you move it here.")
            : String(localized: "mdoc permanently forgets these identities' originals in this Project. In document text, each merged name shows its own alias again. A document outside this Project keeps them and brings them back when you move it here.")
    }

    private func present<Item>(_ item: Binding<Item?>) -> Binding<Bool> {
        Binding(get: { item.wrappedValue != nil }, set: { if !$0 { item.wrappedValue = nil } })
    }
}

/// One group of a Project's names: the alias it shows as and its wordings,
/// Unused, each merged name with Separate, each duplicate with Merge, and
/// the last refusal.
struct ProjectNameRowView: View {
    enum Action {
        case merge(NameRow.Duplicate)
        case separate(NameView)
        case changeCategory(Category)
    }

    let row: NameRow
    let refusal: NameRefusal?
    let act: (Action) -> Void

    var body: some View {
        VStack(alignment: .leading, spacing: Space.xxs) {
            HStack(spacing: Space.s) {
                AliasTag(alias: row.name.alias, category: row.name.category)
                Spacer(minLength: Space.xs)
                if row.unused {
                    Text("Unused")
                        .font(Typography.caption)
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("project-name-unused")
                }
            }
            if !row.name.wordings.isEmpty {
                UnhyphenatedText(row.name.wordings.onOneLine.joined(separator: " · "), style: .caption1, color: .secondaryLabel)
            }
            ForEach(row.members) { member in
                line(
                    String(localized: "Merged: \(member.alias) · \(member.wordings.onOneLine.first ?? "")"),
                    button: "Separate", id: "project-name-separate"
                ) { act(.separate(member)) }
            }
            ForEach(row.duplicates, id: \.other.id) { duplicate in
                line(sameNameAs(duplicate.other), button: "Merge", id: "project-name-merge") {
                    act(.merge(duplicate))
                }
            }
            if let refusal {
                Text(refusal.message)
                    .font(Typography.caption)
                    .foregroundStyle(.red)
                    .accessibilityIdentifier("project-name-refusal")
                // Only while a duplicate of that category is still apart.
                if case .otherCategory(let theirs) = refusal, theirs != row.name.category,
                   row.duplicates.contains(where: { $0.other.category == theirs }) {
                    Button("Change to \(theirs.label)") { act(.changeCategory(theirs)) }
                        .font(Typography.caption)
                        .buttonStyle(.borderless)
                        .accessibilityIdentifier("project-name-change-category")
                }
            }
        }
        .padding(.vertical, Space.xxs)
        .accessibilityElement(children: .contain)
        .accessibilityIdentifier("project-name-row")
    }

    /// "Same name as PERSON_7", with its category when that differs.
    private func sameNameAs(_ other: NameView) -> String {
        other.category == row.name.category
            ? String(localized: "Same name as \(other.alias)")
            : String(localized: "Same name as \(other.alias) (\(other.category.label))")
    }

    /// A line under the row with its action.
    private func line(_ text: String, button: LocalizedStringKey, id: String, action: @escaping () -> Void) -> some View {
        HStack(spacing: Space.s) {
            Text(text)
                .font(Typography.caption)
                .foregroundStyle(.secondary)
            Spacer(minLength: Space.xs)
            Button(button, action: action)
                .font(Typography.caption)
                .buttonStyle(.borderless)
                .accessibilityIdentifier(id)
        }
    }
}
