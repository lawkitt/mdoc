import Foundation

/// A Project's names table held in memory behind `ProjectNames`, changed by
/// the names spec's rules for the door (docs/specs/names.md, The door): the
/// names list's tests and its UI suite run on it until #1642 gives the app
/// the Vault's table, as desktop's list does on its own stand-in (#1641).
/// Its changes stay in memory.
final class StandInNames: ProjectNames {
    struct Name: Hashable {
        var view: NameView
        /// Its aliases before this one, oldest first.
        var earlier: [String] = []
        /// Given by a rename, not generated.
        var custom = false
    }

    private(set) var table: [Name]
    private var used: Set<String>

    init(_ names: [Name], used: Set<String>) {
        table = names
        self.used = used
    }

    var canChange: Bool { true }
    func names() -> [NameView] { table.map(\.view) }
    func namesInUse() -> Set<String> { used }

    func rename(_ name: String, to alias: String) throws {
        let at = try live(name)
        guard Self.isValid(alias) else { throw NameRefusal.invalidAlias }
        guard alias != table[at].view.alias else { return }
        if let holder = holder(of: alias), holder != name {
            throw NameRefusal.aliasHeld(alias: alias, by: holder)
        }
        // Custom, unless it takes back one of its own generated aliases.
        let takenBack = table[at].earlier.contains(alias)
        give(alias, to: at, custom: !(takenBack && Category.allCases.contains { Self.number(of: alias, in: $0) != nil }))
    }

    func setCategory(_ name: String, to category: Category) throws {
        let root = shown(try live(name))
        let group = table.indices.filter { !table[$0].view.forgotten && shown($0) == root }
        // Staged: a refusal changes no name of the group.
        let before = table
        do {
            for at in group where table[at].view.category != category {
                try recategorize(at, category)
            }
        } catch {
            table = before
            throw error
        }
    }

    /// One name to `category`: a generated alias stays when it is of that
    /// category already (Decision 87), else becomes its latest earlier
    /// generated alias of that category, else a new one (the Vault's
    /// `recategorize`).
    private func recategorize(_ at: Int, _ category: Category) throws {
        if !table[at].custom && Self.number(of: table[at].view.alias, in: category) == nil {
            let back = table[at].earlier.last { Self.number(of: $0, in: category) != nil }
            guard let alias = back ?? nextAlias(category) else { throw NameRefusal.noAlias(category) }
            give(alias, to: at, custom: false)
        }
        table[at].view.category = category
    }

    func merge(_ name: String, into: String) throws {
        let at = try live(name), target = try live(into)
        guard table[at].view.mergedInto == nil, shown(target) != at else { throw NameRefusal.changed }
        let theirs = table[shown(target)].view.category
        guard theirs == table[at].view.category else { throw NameRefusal.otherCategory(theirs) }
        table[at].view.mergedInto = into
    }

    func unmerge(_ name: String) throws {
        let at = try live(name)
        guard table[at].view.mergedInto != nil else { throw NameRefusal.changed }
        table[at].view.mergedInto = nil
    }

    func forget(_ name: String) throws {
        let at = try live(name)
        for other in table.indices where passes(other, through: at) {
            table[other].view.wordings = []
            table[other].view.forgotten = true
        }
    }

    // MARK: The rules' reads

    /// The index of `id`, a name not forgotten.
    private func live(_ id: String) throws -> Int {
        guard let at = table.firstIndex(where: { $0.view.id == id }), !table[at].view.forgotten else {
            throw NameRefusal.changed
        }
        return at
    }

    /// The name `at` shows as: the end of its links.
    private func shown(_ at: Int) -> Int {
        var at = at
        var seen: Set<Int> = []
        while seen.insert(at).inserted, let next = table[at].view.mergedInto,
              let into = table.firstIndex(where: { $0.view.id == next }) {
            at = into
        }
        return at
    }

    /// Whether `at`'s links pass through `name`, or it is `name`.
    private func passes(_ at: Int, through name: Int) -> Bool {
        var at = at
        var seen: Set<Int> = []
        while seen.insert(at).inserted {
            if at == name { return true }
            guard let next = table[at].view.mergedInto, let into = table.firstIndex(where: { $0.view.id == next }) else {
                return false
            }
            at = into
        }
        return false
    }

    /// The name that holds `alias`, now or before.
    private func holder(of alias: String) -> String? {
        table.first { $0.view.alias == alias || $0.earlier.contains(alias) }?.view.id
    }

    /// `alias` for name `at`: its old one joins its earlier aliases, and
    /// one of its earlier ones is taken back.
    private func give(_ alias: String, to at: Int, custom: Bool) {
        table[at].earlier.removeAll { $0 == alias }
        table[at].earlier.append(table[at].view.alias)
        table[at].view.alias = alias
        table[at].custom = custom
    }

    /// The next generated alias of `category`: one past the highest held
    /// or held before, none past `lastNumber`.
    private func nextAlias(_ category: Category) -> String? {
        let held = table.flatMap { [$0.view.alias] + $0.earlier }.compactMap { Self.number(of: $0, in: category) }
        let next = (held.max() ?? 0) + 1
        return next <= Self.lastNumber ? "\(Self.token(category))_\(next)" : nil
    }

    // MARK: Aliases

    /// What a rename takes: a letter first, a letter or digit last, and
    /// only letters, digits, - and _ (mdoc-pii's `valid_alias`).
    static func isValid(_ alias: String) -> Bool {
        guard let first = alias.unicodeScalars.first, let last = alias.unicodeScalars.last, alias.utf8.count <= 128 else {
            return false
        }
        let letters = CharacterSet(charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz")
        let digits = CharacterSet(charactersIn: "0123456789")
        let allowed = letters.union(digits).union(CharacterSet(charactersIn: "-_"))
        return letters.contains(first) && letters.union(digits).contains(last)
            && alias.unicodeScalars.allSatisfy { allowed.contains($0) }
    }

    /// mdoc-pii's `MAX_ALIAS_NUMBER`: the last generated alias's number.
    static let lastNumber = 999_999_999

    /// The number of a generated alias of `category`, as `PERSON_3`: one
    /// to nine ASCII digits, zero too, as the core's `parse_alias` reads
    /// them.
    static func number(of alias: String, in category: Category) -> Int? {
        let prefix = "\(token(category))_"
        let digits = alias.dropFirst(prefix.count)
        guard alias.hasPrefix(prefix), (1...9).contains(digits.count), digits.allSatisfy({ ("0"..."9").contains($0) })
        else { return nil }
        return Int(digits)
    }

    /// mdoc-pii's `Category::token`.
    static func token(_ category: Category) -> String {
        switch category {
        case .person: "PERSON"
        case .organization: "ORG"
        case .email: "EMAIL"
        case .url: "URL"
        case .phone: "PHONE"
        case .address: "ADDRESS"
        case .identity: "IDENTITY"
        case .tax: "TAX"
        case .bank: "BANK"
        case .caseNumber: "CASE"
        case .date: "DATE"
        case .other: "REDACTED"
        }
    }
}

extension StandInNames {
    /// The UI suite's names (`MDOC_STAND_IN_NAMES=1`), desktop's test table
    /// (#1641) and a merged name: Ann Lee, also held by the unused ORG_1;
    /// Bob Roe with Dee merged into him.
    static func sample() -> StandInNames {
        func name(_ id: String, _ alias: String, _ wordings: [String], _ category: Category = .person,
                  into: String? = nil) -> Name {
            Name(view: NameView(id: id, alias: alias, category: category, wordings: wordings, mergedInto: into))
        }
        return StandInNames([
            name("a", "PERSON_1", ["Ann Lee"]),
            name("b", "PERSON_2", ["Bob Roe", "B. Roe"]),
            name("c", "ORG_1", ["Acme", "Ann Lee"], .organization),
            name("d", "PERSON_3", ["Dee"], into: "b"),
        ], used: ["a", "b", "d"])
    }
}
