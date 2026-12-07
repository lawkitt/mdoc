import Foundation

// A Project's names as its page's list reads and changes them, in the shape
// of the names spec's door (docs/specs/names.md, The door): every name by
// id, with its alias, category, wordings and link. Until #1622 part 2b puts
// reviews on the Vault's table, a release reads the mapping's names
// (`ReadOnlyNames`); the tests and the UI suite act on the table
// (`CoreNames`, #1642).

/// One name of a Project's table (the door's `NameView`).
struct NameView: Identifiable, Hashable, Sendable {
    var id: String
    var alias: String
    var category: Category
    /// The wordings it stands for, the one restore puts back first; none
    /// once forgotten.
    var wordings: [String]
    /// The name it is linked into, which it shows as (Decision 15).
    var mergedInto: String?
    var forgotten = false
}

/// Why the names refused an action: it changed nothing (the door's
/// `NameError`).
enum NameRefusal: Error, Equatable, Sendable {
    /// Another name holds the alias, or held it (Decision 27).
    case aliasHeld(alias: String, by: String)
    case invalidAlias
    /// Merge across categories: change one first (Decision 48).
    case otherCategory(Category)
    /// The name changed under the action: merged, forgotten, gone or in
    /// one group already.
    case changed
    /// Every generated alias of the category is held or was, up to the
    /// core's last number.
    case noAlias(Category)
    /// The mapping's names can't change here (`ReadOnlyNames`).
    case readOnly
    /// Reading or writing the table failed.
    case storage(String)

    var message: String {
        switch self {
        case .aliasHeld(let alias, _):
            String(localized: "\(alias) is another name's alias, given to it or used before. Choose another alias.")
        case .invalidAlias:
            String(localized: "An alias starts with a letter and holds only letters, digits, - and _.")
        case .otherCategory(let theirs):
            String(localized: "That name's category is \(theirs.label). Give this one the same category first, then merge.")
        case .changed:
            String(localized: "That name changed meanwhile. Try again.")
        case .noAlias(let category):
            String(localized: "No \(category.label) alias is left. Give the name an alias of your own first.")
        case .readOnly:
            String(localized: "A Project's names change in its documents for now.")
        case .storage(let message):
            String(localized: "The names couldn't be saved: \(message)")
        }
    }
}

/// A Project's names, through the door. Every action takes the name
/// given, and a refused one throws `NameRefusal` and changes nothing.
protocol ProjectNames: AnyObject {
    /// Whether the actions are offered: false for the mapping's names.
    var canChange: Bool { get }
    /// Every name, forgotten ones too, in the order they were made.
    func names() -> [NameView]
    /// The names a document of the Project refers to (Decision 34).
    func namesInUse() -> Set<String>
    func rename(_ name: String, to alias: String) throws
    /// The name and every name whose links pass through it (Decision 47).
    func setCategory(_ name: String, to category: Category) throws
    func merge(_ name: String, into: String) throws
    func unmerge(_ name: String) throws
    /// Erases the wordings of the name and of each name whose links pass
    /// through it (Decision 16).
    func forget(_ name: String) throws
    /// Reads the names as stored: true when another handle changed them
    /// since, so the list reads them again (Decision 35).
    func reload() -> Bool
}

extension ProjectNames {
    func reload() -> Bool { false }
}

/// One row of the names list: a group that shows as one name.
struct NameRow: Identifiable, Hashable, Sendable {
    /// The name the group shows as; the row's actions pass it.
    var name: NameView
    /// The names linked into it, each with its Unmerge (Decision 48).
    var members: [NameView]
    /// No document of the Project refers to a name of the group.
    var unused: Bool
    /// The groups apart from it that hold one of its wordings (Decisions 25
    /// and 75).
    var duplicates: [Duplicate]

    var id: String { name.id }

    /// The group's wordings, the shown name's first.
    var wordings: [String] { ([name] + members).flatMap(\.wordings) }

    struct Duplicate: Hashable, Sendable {
        var other: NameView
        var wording: String
    }

    /// The rows of `names`, in the order of the names they show as;
    /// forgotten names have none (desktop's `names::list::rows`). Linear
    /// in the names and their shared wordings.
    static func rows(_ names: [NameView], inUse: Set<String>) -> [NameRow] {
        let byID = Dictionary(names.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        var shownAs: [String: String] = [:]
        func shown(_ name: NameView) -> String {
            if let known = shownAs[name.id] { return known }
            var at = name
            var path: [String] = []
            var seen: Set<String> = []
            while !at.forgotten, let next = at.mergedInto.flatMap({ byID[$0] }), seen.insert(at.id).inserted {
                path.append(at.id)
                if let known = shownAs[next.id] {
                    at = byID[known] ?? next
                    break
                }
                at = next
            }
            for id in path { shownAs[id] = at.id }
            shownAs[name.id] = at.id
            return at.id
        }
        var members: [String: [NameView]] = [:]
        for name in names where !name.forgotten {
            let root = shown(name)
            if root != name.id { members[root, default: []].append(name) }
        }
        var rows = names.filter { !$0.forgotten && shown($0) == $0.id }.map { root in
            NameRow(name: root, members: members[root.id] ?? [], unused: false, duplicates: [])
        }
        let wordings = rows.map(\.wordings)
        var holders: [String: [Int]] = [:]
        for (index, group) in wordings.enumerated() {
            for wording in Set(group) { holders[wording, default: []].append(index) }
        }
        for index in rows.indices {
            let ids = [rows[index].name.id] + rows[index].members.map(\.id)
            rows[index].unused = !ids.contains { inUse.contains($0) }
            // Each other group's first wording shared with this one, in the
            // other groups' order.
            var shared: [Int: String] = [:]
            for wording in wordings[index] {
                for other in holders[wording] ?? [] where other != index && shared[other] == nil {
                    shared[other] = wording
                }
            }
            rows[index].duplicates = shared.keys.sorted().map { Duplicate(other: rows[$0].name, wording: shared[$0]!) }
        }
        return rows
    }

    /// The rows matching `query` (by alias or wording), grouped by category
    /// in the categories' order, each group by alias.
    static func grouped(_ rows: [NameRow], matching query: String) -> [(Category, [NameRow])] {
        let needle = query.trimmingCharacters(in: .whitespaces)
        let found = rows.filter { row in
            needle.isEmpty || ([row.name] + row.members).contains { $0.alias.localizedStandardContains(needle) }
                || row.wordings.contains { $0.localizedStandardContains(needle) }
        }
        return Category.allCases.compactMap { category in
            let group = found.filter { $0.name.category == category }
                .sorted { $0.name.alias.localizedStandardCompare($1.name.alias) == .orderedAscending }
            return group.isEmpty ? nil : (category, group)
        }
    }
}

/// A release's names until #1622 part 2b: the Project page's names as the
/// mapping exports them, one per alias, each counted as used, with no
/// action. Linear in the names and their wordings.
final class ReadOnlyNames: ProjectNames {
    private let rows: [NameView]

    init(_ names: [ProjectNameRow]) {
        var rows: [NameView] = []
        var byAlias: [String: (row: Int, wordings: Set<String>)] = [:]
        for name in names {
            let at = byAlias[name.alias]?.row ?? rows.count
            if at == rows.count {
                rows.append(NameView(id: name.alias, alias: name.alias, category: name.category, wordings: []))
                byAlias[name.alias] = (at, [])
            }
            for wording in name.originals where byAlias[name.alias]!.wordings.insert(wording).inserted {
                rows[at].wordings.append(wording)
            }
        }
        self.rows = rows
    }

    var canChange: Bool { false }
    func names() -> [NameView] { rows }
    func namesInUse() -> Set<String> { Set(rows.map(\.id)) }
    func rename(_ name: String, to alias: String) throws { throw NameRefusal.readOnly }
    func setCategory(_ name: String, to category: Category) throws { throw NameRefusal.readOnly }
    func merge(_ name: String, into: String) throws { throw NameRefusal.readOnly }
    func unmerge(_ name: String) throws { throw NameRefusal.readOnly }
    func forget(_ name: String) throws { throw NameRefusal.readOnly }
}
