import Foundation
import MdocFFI

// A Project's names as its page's list reads and changes them: every name by
// id, with its alias, category, wordings and link (docs/specs/names.md),
// in the Vault (`CoreNames`, #1642).

/// One name of a Project.
struct NameView: Identifiable, Hashable, Sendable {
    var id: String
    var alias: String
    var category: Category
    /// The wordings it stands for, the one restore puts back first.
    var wordings: [String]
    /// How many of `wordings` it goes by; the others stand only where the
    /// user put them under it.
    var called: Int
    /// The name it is linked into, which it shows as.
    var mergedInto: String?
}

extension [String] {
    /// Names' words as they read, each once, in their order.
    var onOneLine: [String] {
        var seen = Set<String>()
        return map { nameOnOneLine(words: $0) }.filter { seen.insert($0).inserted }
    }
}

/// Why the names refused an action: it changed nothing.
enum NameRefusal: Error, Equatable, Sendable {
    /// An alias is made of Latin letters.
    case noLabel
    /// An alias may not be a word of a known name.
    case knownWord
    /// Merge across categories: change one first.
    case otherCategory(Category)
    /// The name changed under the action: merged, forgotten, gone, in
    /// one group already, or its group not the one shown (ADR 0130).
    case changed
    /// Reading or writing the names failed.
    case storage(String)

    var message: String {
        switch self {
        case .noLabel:
            String(localized: "Write the alias in Latin letters.")
        case .knownWord:
            String(localized: "That is a word of a name mdoc knows. Choose another one.")
        case .otherCategory(let theirs):
            String(localized: "That name's category is \(theirs.label). Give this one the same category first, then merge.")
        case .changed:
            String(localized: "That name changed meanwhile. Try again.")
        case .storage(let message):
            String(localized: "The names couldn't be saved: \(message)")
        }
    }

    /// Why reading the names failed, under the list's "Names couldn't be
    /// read".
    var readMessage: String {
        if case .storage(let why) = self { why } else { message }
    }
}

/// A Project's names. Every action takes the name
/// given, and a refused one throws `NameRefusal` and changes nothing.
/// `seen`: the names it is about, as the list showed them; one that another
/// window changed since refuses it with `changed` (ADR 0130).
protocol ProjectNames: AnyObject {
    /// Every name as stored, in the order they were made; a read that failed
    /// throws `NameRefusal.storage`, and the list says so.
    func names() throws -> [NameView]
    /// The names a document of the Project refers to.
    func namesInUse() throws -> Set<String>
    /// `label`: what stands before the name's number.
    func rename(_ name: String, to label: String, seen: [NameView]) throws
    /// The alias that `rename` would give; throws as it would. Nothing
    /// changes.
    func renamed(_ name: String, to label: String) throws -> String
    /// The name and every name whose links pass through it.
    func setCategory(_ name: String, to category: Category, seen: [NameView]) throws
    /// The fuller name keeps its alias, or else `into`, the one chosen.
    func merge(_ name: String, into: String, seen: [NameView]) throws
    func separate(_ name: String, seen: [NameView]) throws
    /// Erases the wordings of the name and of each name whose links pass
    /// through it: `seen`, all of them.
    func forget(_ name: String, seen: [NameView]) throws
}

/// One row of the names list: a group that shows as one name.
struct NameRow: Identifiable, Hashable, Sendable {
    /// The name the group shows as; the row's actions pass it.
    var name: NameView
    /// The names linked into it, each with its Separate.
    var members: [NameView]
    /// No document of the Project refers to a name of the group.
    var unused: Bool
    /// The groups apart from it that go by one of its wordings too.
    var duplicates: [Duplicate]

    var id: String { name.id }

    /// The name it shows as, then those linked into it.
    var names: [NameView] { [name] + members }

    /// The group's wordings, the shown name's first.
    var wordings: [String] { names.flatMap(\.wordings) }

    /// What the row is called where one line names it.
    var title: String { wordings.onOneLine.first ?? name.alias }

    /// Those that its names go by.
    var called: [String] { names.flatMap { $0.wordings.prefix($0.called) } }

    struct Duplicate: Hashable, Sendable {
        /// The name the group shows as, then those linked into it.
        var names: [NameView]
        var wording: String

        var other: NameView { names[0] }
    }

    /// The rows of `names`, in the order of the names they show as (desktop's
    /// `names::list::rows`). Linear in the names and their shared wordings.
    static func rows(_ names: [NameView], inUse: Set<String>) -> [NameRow] {
        let byID = Dictionary(names.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        var shownAs: [String: String] = [:]
        func shown(_ name: NameView) -> String {
            if let known = shownAs[name.id] { return known }
            var at = name
            var path: [String] = []
            var seen: Set<String> = []
            while let next = at.mergedInto.flatMap({ byID[$0] }), seen.insert(at.id).inserted {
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
        for name in names {
            let root = shown(name)
            if root != name.id { members[root, default: []].append(name) }
        }
        var rows = names.filter { shown($0) == $0.id }.map { root in
            NameRow(name: root, members: members[root.id] ?? [], unused: false, duplicates: [])
        }
        let wordings = rows.map(\.called)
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
            rows[index].duplicates = shared.keys.sorted().map { Duplicate(names: rows[$0].names, wording: shared[$0]!) }
        }
        return rows
    }

    /// Whether the search `typed` finds the row: by a wording, or by an alias
    /// as `aliasHas` reads it.
    func found(by typed: String) -> Bool {
        let typed = typed.trimmingCharacters(in: .whitespaces)
        return typed.isEmpty || wordings.onOneLine.contains { $0.localizedStandardContains(typed) }
            || names.contains { aliasHas(alias: $0.alias, category: $0.category, typed: typed) }
    }

    /// Whether the user may make this one and `other` one: of one category, and
    /// both have words to know them by.
    func mayBe(_ other: NameRow) -> Bool {
        other.id != id && other.name.category == name.category && !wordings.isEmpty && !other.wordings.isEmpty
    }

    /// Those of `rows` that this one may be made one with, by the alphabet.
    func others(in rows: [NameRow]) -> [NameRow] {
        rows.filter(mayBe)
            .sorted { $0.title.localizedStandardCompare($1.title) == .orderedAscending }
    }

    /// The rows matching `query` (by alias or wording), grouped by category
    /// in the categories' order, each group by alias.
    static func grouped(_ rows: [NameRow], matching query: String) -> [(Category, [NameRow])] {
        let found = rows.filter { $0.found(by: query) }
        return Category.allCases.compactMap { category in
            let group = found.filter { $0.name.category == category }
                .sorted { $0.name.alias.localizedStandardCompare($1.name.alias) == .orderedAscending }
            return group.isEmpty ? nil : (category, group)
        }
    }
}

/// The names of a library with no Vault (`UnavailableLibrary`, the
/// tests' stand-ins): they can't be read, and nothing changes them.
final class NoNames: ProjectNames {
    private var unread: NameRefusal { .storage(String(localized: "The library isn't open.")) }

    func names() throws -> [NameView] { throw unread }
    func namesInUse() throws -> Set<String> { throw unread }
    func rename(_ name: String, to label: String, seen: [NameView]) throws { throw unread }
    func renamed(_ name: String, to label: String) throws -> String { throw unread }
    func setCategory(_ name: String, to category: Category, seen: [NameView]) throws { throw unread }
    func merge(_ name: String, into: String, seen: [NameView]) throws { throw unread }
    func separate(_ name: String, seen: [NameView]) throws { throw unread }
    func forget(_ name: String, seen: [NameView]) throws { throw unread }
}
