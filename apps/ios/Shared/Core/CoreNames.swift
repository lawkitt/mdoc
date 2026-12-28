import Foundation
import MdocFFI

/// A Project's names in the Vault (#1642), through the core's names
/// exports: a refusal comes back as `NameRefusal`.
final class CoreNames: ProjectNames {
    private let vault: MdocFFI.Vault
    private let project: String
    /// After each action: saved replies restore from the names as they are.
    private let changed: () -> Void

    init(vault: MdocFFI.Vault, project: ProjectID, changed: @escaping () -> Void = {}) {
        self.vault = vault
        self.project = project.rawValue
        self.changed = changed
    }

    /// A failed read throws, so the list shows the error, not an empty or
    /// stale list.
    func names() throws -> [NameView] {
        var read: [TableName] = []
        try refused { read = try vault.projectNames(projectId: project) }
        return read.map(NameView.init)
    }

    /// The names the Project's documents refer to, as their last saves
    /// recorded them.
    func namesInUse() throws -> Set<String> {
        var used: [String] = []
        try refused { used = try vault.namesInUse(projectId: project) }
        return Set(used)
    }

    func rename(_ name: String, to label: String, seen: [NameView]) throws {
        try act { try vault.renameName(projectId: project, name: name, label: label, seen: seen.map(\.shown)) }
    }

    func renamed(_ name: String, to label: String) throws -> String {
        var alias = ""
        try refused { alias = try vault.renamed(projectId: project, name: name, label: label) }
        return alias
    }

    func setCategory(_ name: String, to category: Category, seen: [NameView]) throws {
        try act {
            try vault.setNameCategory(projectId: project, name: name, category: category, seen: seen.map(\.shown))
        }
    }

    func merge(_ name: String, into: String, seen: [NameView]) throws {
        try act { try vault.mergeName(projectId: project, name: name, into: into, seen: seen.map(\.shown)) }
    }

    func separate(_ name: String, seen: [NameView]) throws {
        try act { try vault.separateName(projectId: project, name: name, seen: seen.map(\.shown)) }
    }

    func forget(_ name: String, seen: [NameView]) throws {
        try act { try vault.forgetName(projectId: project, name: name, seen: seen.map(\.shown)) }
    }

    private func act(_ action: () throws -> Void) throws {
        defer { changed() }
        try refused(action)
    }

    private func refused(_ action: () throws -> Void) throws {
        do {
            try action()
        } catch let refusal as TableRefusal {
            throw NameRefusal(refusal)
        }
    }
}

private extension NameView {
    init(_ name: TableName) {
        self.init(id: name.id, alias: name.alias, category: name.category, wordings: name.wordings,
                  called: Int(name.called), mergedInto: name.mergedInto)
    }

    var shown: TableName {
        TableName(id: id, alias: alias, category: category, wordings: wordings, called: UInt64(called), mergedInto: mergedInto)
    }
}

extension NameRefusal {
    /// The core's refusal as the list shows it. A Project gone under the
    /// list reads as a change: the page closes with it.
    init(_ refusal: TableRefusal) {
        switch refusal {
        case .NoLabel: self = .noLabel
        case .KnownWord: self = .knownWord
        case .OtherCategory(let category): self = .otherCategory(category)
        case .Changed, .Gone: self = .changed
        case .Store(let message): self = .storage(message)
        }
    }
}
