import Foundation
import MdocFFI

/// A Project's names on the Vault's table (#1642), through the core's
/// names exports: each read and action goes to the door every window of
/// the Vault handle shares, and a refusal comes back as `NameRefusal`.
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
        return read.map { name in
            NameView(id: name.id, alias: name.alias, category: name.category, wordings: name.wordings,
                     mergedInto: name.mergedInto)
        }
    }

    /// The names the Project's documents refer to, as their last saves
    /// recorded them (Decision 34).
    func namesInUse() throws -> Set<String> {
        var used: [String] = []
        try refused { used = try vault.namesInUse(projectId: project) }
        return Set(used)
    }

    func rename(_ name: String, to label: String) throws {
        try act { try vault.renameName(projectId: project, name: name, label: label) }
    }

    func setCategory(_ name: String, to category: Category) throws {
        try act { try vault.setNameCategory(projectId: project, name: name, category: category) }
    }

    func merge(_ name: String, into: String) throws {
        try act { try vault.mergeName(projectId: project, name: name, into: into) }
    }

    func separate(_ name: String) throws {
        try act { try vault.separateName(projectId: project, name: name) }
    }

    func forget(_ name: String, seen: [String]) throws {
        try act { try vault.forgetName(projectId: project, name: name, seen: seen) }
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
