import Foundation
import MdocFFI

/// What the Restore with mdoc extension reads and writes (#1091 Decisions
/// 20 and 37): the Vault's Projects and Unfiled documents, a reply restored
/// with one of them, and the reply saved as a new reply file. Nothing else
/// is written, not even the manifest; the app picks a saved reply up
/// through `Library.takeInChanges`.
protocol ReplyStore: AnyObject, Sendable {
    /// The places a reply can restore with, as the picker lists them.
    func places() -> RestorePlaces
    /// Where `reply`'s text was most likely shared from, by what mdoc
    /// recorded it handed out (#1781): one place, a tie, or none. Throws
    /// when that could not be read.
    func sentFrom(_ reply: String) throws -> [RestorePlace]
    /// `reply` restored as saving it with `place` would restore it.
    func restore(_ reply: String, with place: RestorePlace) throws -> RestoreResult
    /// Saves `reply`, as received, for `place`: a Project's reply, or an
    /// Unfiled document's.
    func save(_ reply: String, with place: RestorePlace, title: String) throws -> SavedReply
}

/// The Restore picker's places: Projects, pinned first, then most recently
/// updated (#1091 Decision 28), then Unfiled documents, most recently
/// updated first.
struct RestorePlaces: Equatable, Sendable {
    /// A Project with what tells it from another of the same name.
    struct Project: Identifiable, Equatable, Sendable {
        var summary: ProjectSummary
        var documents: Int
        var created: Date

        var id: ProjectID { summary.id }
        var name: String { summary.name }
    }

    let projects: [Project]
    let unfiled: [LibraryDocument]
    /// When each Project was created and each document last changed: to the
    /// minute, or to the second where two of one name would read the same.
    let dates: [RestorePlace: String]

    init(projects: [Project], unfiled: [LibraryDocument]) {
        self.projects = projects
        self.unfiled = unfiled
        let entries =
            projects.map { (RestorePlace.project($0.id), $0.name, $0.created) }
            + unfiled.map { (RestorePlace.document($0.id), $0.title, $0.updated) }
        let short = entries.map { $0.2.formatted(date: .abbreviated, time: .shortened) }
        let seen = Dictionary(zip(entries, short).map { ([$0.1, $1], 1) }, uniquingKeysWith: +)
        dates = Dictionary(
            zip(entries, short).map { entry, short in
                let alone = seen[[entry.1, short]] == 1
                return (entry.0, alone ? short : entry.2.formatted(date: .abbreviated, time: .standard))
            }, uniquingKeysWith: { first, _ in first })
    }

    static let empty = RestorePlaces(projects: [], unfiled: [])

    var all: [RestorePlace] {
        projects.map { .project($0.id) } + unfiled.map { .document($0.id) }
    }

    var isEmpty: Bool { projects.isEmpty && unfiled.isEmpty }

    func contains(_ place: RestorePlace) -> Bool { all.contains(place) }

    /// The one place a reply was sent from, if it is here. Several stay
    /// several though only one of them is here.
    func only(_ sent: [RestorePlace]) -> RestorePlace? {
        sent.count == 1 ? sent.first.flatMap { contains($0) ? $0 : nil } : nil
    }

    func name(of place: RestorePlace) -> String? {
        switch place {
        case .project(let id): projects.first { $0.id == id }?.name
        case .document(let id): unfiled.first { $0.id == id }?.title
        }
    }

    /// The line under a place's name, as names repeat. A menu cuts a long
    /// line short, so the date comes before a document's kind.
    func detail(of place: RestorePlace) -> String? {
        let date = dates[place] ?? ""
        switch place {
        case .project(let id):
            return projects.first { $0.id == id }.map {
                String(localized: "\($0.documents) documents · created \(date)")
            }
        case .document(let id):
            return unfiled.first { $0.id == id }.map {
                switch $0.kind {
                case .pdf: String(localized: "Unfiled · changed \(date) · PDF")
                case .docx: String(localized: "Unfiled · changed \(date) · Word")
                case .image: String(localized: "Unfiled · changed \(date) · Photo")
                case .scan: String(localized: "Unfiled · changed \(date) · Scan")
                // Every other file too: no kind to name.
                case .text: String(localized: "Unfiled · changed \(date)")
                }
            }
        }
    }
}

/// The extension's store over the core's `ReplyVault`: the Vault folder the
/// app made, opened with the shared Keychain key. A Vault folder that does
/// not exist yet is refused, never made.
final class VaultReplyStore: ReplyStore, @unchecked Sendable {
    private let vault: MdocFFI.ReplyVault

    init(storage: MdocStorage, keys: any VaultKeyStore) throws {
        guard FileManager.default.fileExists(atPath: storage.vault.path) else {
            throw CoreError.refused(String(localized: "Open mdoc first: it has nothing to restore with yet."))
        }
        vault = try vaultCall { try MdocFFI.ReplyVault.open(root: storage.vault.path, key: try keys.key()) }
    }

    func places() -> RestorePlaces {
        RestorePlaces(
            projects: vault.projects().map {
                RestorePlaces.Project(
                    summary: ProjectSummary($0), documents: Int($0.documents),
                    created: Date(timeIntervalSince1970: TimeInterval($0.created)))
            },
            unfiled: vault.unfiled().map { LibraryDocument($0, id: DocumentID(rawValue: $0.id)) })
    }

    func sentFrom(_ reply: String) throws -> [RestorePlace] {
        try vaultCall { try vault.replyPlaces(markdown: reply) }.map(RestorePlace.init)
    }

    func restore(_ reply: String, with place: RestorePlace) throws -> RestoreResult {
        let restored = Result {
            RestoreResult(try vaultCall { try vault.restoreText(sharedFrom: place.sharedFrom, markdown: reply) })
        }
        // Asked after the restore, so no change before it is missed.
        try requireThere(place)
        return try restored.get()
    }

    func save(_ reply: String, with place: RestorePlace, title: String) throws -> SavedReply {
        try requireThere(place)
        return SavedReply(try vaultCall {
            try vault.saveReply(sharedFrom: place.sharedFrom, title: title, sourceApp: nil, markdown: reply)
        })
    }

    /// The place is still what the user was shown, as the app may have
    /// changed the Vault since: a Project deleted, or a document deleted or
    /// moved into a Project, whose names it would then restore with, is
    /// refused.
    private func requireThere(_ place: RestorePlace) throws {
        _ = try vaultCall { try vault.refresh() }
        guard !places().contains(place) else { return }
        switch place {
        case .project: throw CoreError.projectRefused(String(localized: "That Project is no longer in mdoc."))
        case .document: throw CoreError.projectRefused(String(localized: "That document is no longer in Unfiled."))
        }
    }
}

extension RestorePlace {
    init(_ from: SharedFrom) {
        switch from {
        case .project(let id): self = .project(ProjectID(rawValue: id))
        case .document(let id): self = .document(DocumentID(rawValue: id))
        }
    }

    /// What the core restores and saves a reply with: a Project, or an
    /// Unfiled document.
    var sharedFrom: SharedFrom {
        switch self {
        case .project(let id): .project(id: id.rawValue)
        case .document(let id): .document(id: id.rawValue)
        }
    }
}

extension SavedReply {
    init(_ info: ReplyInfo) {
        self.init(
            id: ReplyID(rawValue: info.id), title: info.title, sourceApp: info.sourceApp,
            created: Date(timeIntervalSince1970: TimeInterval(info.created)))
    }
}

extension LibraryDocument {
    /// A saved document as the Vault's manifest lists it, by `id`.
    init(_ info: DocumentInfo, id: DocumentID) {
        self.init(
            id: id, title: info.title, projectID: info.projectId.map(ProjectID.init),
            kind: SourceKind(info.sourceKind), phase: info.phase, pendingCount: Int(info.proposed),
            updated: Date(timeIntervalSince1970: TimeInterval(info.updated)),
            candidateCount: Int(info.proposed + info.replaced + info.kept), origin: info.origin)
    }
}

/// Runs a core call and turns its error into the app's.
private func vaultCall<T>(_ call: () throws -> T) throws -> T {
    do {
        return try call()
    } catch let error as CoreError {
        throw error
    } catch {
        throw CoreError(error)
    }
}
