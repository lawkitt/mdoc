import SwiftUI

/// A Project page's names list (#1599): one row per group of names. A row
/// shows Unused when no document refers to it (Decision 34), its merged
/// names with Unmerge (Decision 48), the names apart from it that hold one
/// of its wordings with Merge (Decisions 25 and 75), Rename, refused for an
/// alias another name holds or held (Decision 27), and Forget, which asks
/// first (Decision 39). The names are the Vault's table's (#1642).
struct ProjectNamesList: View {
    let names: NamesListModel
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
            names.newAlias = row.name.alias
            names.renaming = row.name
        }
        // The group as it shows now: Forget erases it, or nothing when
        // another window changed it before the answer (ADR 0130).
        Button("Forget identity…", systemImage: "trash", role: .destructive) {
            names.forgetting = row
        }
    }
}

/// The names list's state on a Project's page: its rows, the refusal
/// under each, and the Rename and Forget asked.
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
    var renaming: NameView?
    var newAlias = ""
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
            act(on: row.id) { try $0.merge(row.name.id, into: other.id) }
        case .unmerge(let member):
            act(on: row.id) { try $0.unmerge(member.id) }
        case .changeCategory(let category):
            act(on: row.id) { try $0.setCategory(row.name.id, to: category) }
        }
    }

    /// Rename's Save: the alias typed, trimmed.
    func rename() {
        guard let name = renaming else { return }
        let alias = newAlias.trimmingCharacters(in: .whitespaces)
        act(on: name.id) { try $0.rename(name.id, to: alias) }
    }

    func forget() {
        guard let row = forgetting else { return }
        act(on: row.id) { try $0.forget(row.name.id, seen: [row.name.id] + row.members.map(\.id)) }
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

/// Rename's alias and Forget's question, once on the page, not per row.
struct NamesListDialogs: ViewModifier {
    @Bindable var names: NamesListModel

    func body(content: Content) -> some View {
        content
            .alert("Rename", isPresented: present($names.renaming)) {
                TextField("New alias", text: $names.newAlias)
                    .textInputAutocapitalization(.characters)
                    .autocorrectionDisabled()
                    .accessibilityIdentifier("project-name-new-alias")
                Button("Cancel", role: .cancel) {}
                Button("Save") { names.rename() }
            }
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
        let quoted = ([row.name] + row.members).map { "“\($0.alias)”" }
        guard let last = quoted.last, quoted.count > 1 else {
            return String(localized: "Forget identity \(quoted.first ?? "")?")
        }
        let rest = quoted.dropLast().joined(separator: ", ")
        return String(localized: "Forget identities \(rest) and \(last)?")
    }

    /// Forget's detail: a merged name shows as itself once forgotten, so
    /// the text of a group changes (names.md, forget).
    static func forgetDetail(_ row: NameRow) -> String {
        row.members.isEmpty
            ? String(localized: "mdoc permanently forgets this identity's originals in this Project. Document text is untouched. A document that came from Unfiled or another Project can show the originals again once it is back there.")
            : String(localized: "mdoc permanently forgets these identities' originals in this Project. In document text, each merged name shows its own alias again. A document that came from Unfiled or another Project can show the originals again once it is back there.")
    }

    private func present<Item>(_ item: Binding<Item?>) -> Binding<Bool> {
        Binding(get: { item.wrappedValue != nil }, set: { if !$0 { item.wrappedValue = nil } })
    }
}

/// One group of a Project's names: the alias it shows as and its wordings,
/// Unused, each merged name with Unmerge, each duplicate with Merge, and
/// the last refusal.
struct ProjectNameRowView: View {
    enum Action {
        case merge(NameView)
        case unmerge(NameView)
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
                UnhyphenatedText(row.name.wordings.joined(separator: " · "), style: .caption1, color: .secondaryLabel)
            }
            ForEach(row.members) { member in
                line(
                    String(localized: "Merged: \(member.alias) · \(member.wordings.first ?? "")"),
                    button: "Unmerge", id: "project-name-unmerge"
                ) { act(.unmerge(member)) }
            }
            ForEach(row.duplicates, id: \.other.id) { duplicate in
                line(sameNameAs(duplicate.other), button: "Merge", id: "project-name-merge") {
                    act(.merge(duplicate.other))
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

    /// "Same name as PERSON_7", with its category when that differs
    /// (Decision 75).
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
