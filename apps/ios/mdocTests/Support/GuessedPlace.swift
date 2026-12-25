import Foundation
import XCTest
@testable import mdoc

/// A Vault with one copy, whose Project is where a reply to it seems to come
/// from.
struct GuessedPlace {
    let core: Core
    let storage: MdocStorage
    let project: ProjectID
    let reply: String
    let restored: String

    func store() throws -> any ReplyStore {
        try RealCore.replyStore(storage: storage, keys: FixedVaultKeyStore())
    }

    /// Bob is `Client_1` in Lease.
    static func lease() throws -> GuessedPlace {
        let (core, storage) = try Fixture.core()
        let lease = try Fixture.createProject("Lease", in: core)
        try copied("Bob Hart wrote.", ["Bob Hart": "Client"], into: lease, core)
        return GuessedPlace(
            core: core, storage: storage, project: lease, reply: "Client_1 agreed.", restored: "Bob Hart agreed.")
    }

    /// A letter whose `names` are replaced under their labels, copied for AI.
    @discardableResult
    static func copied(
        _ text: String, _ names: [String: String], into project: ProjectID?, title: String = "Letter", _ core: Core
    ) throws -> DocumentID {
        let session = try core.library.importDocument(.text(text), title: title, into: project)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.propose(names.keys.map { SampleDocument.Name(wording: $0, category: .person) })
        for (name, label) in names {
            let found = try XCTUnwrap(session.snapshot().candidates.first { $0.original == name })
            _ = try session.rename(found.id, scope: .all, to: label)
        }
        _ = try session.replaceAllPending()
        _ = try session.copyForAI()
        try core.library.saveChanges()
        return session.id
    }
}

/// The Vault's own store, whose next restore fails once, as one does while
/// the phone is locked.
final class LockedOnceReplyStore: ReplyStore, @unchecked Sendable {
    private let base: any ReplyStore
    private var locked = true

    init(_ base: any ReplyStore) { self.base = base }

    func places() -> RestorePlaces { base.places() }
    func sentFrom(_ reply: String) throws -> [RestorePlace] { try base.sentFrom(reply) }
    func restore(_ reply: String, with place: RestorePlace) throws -> RestoreResult {
        if locked {
            locked = false
            throw CoreError.refused("locked")
        }
        return try base.restore(reply, with: place)
    }
    func save(_ reply: String, with place: RestorePlace, title: String) throws -> SavedReply {
        try base.save(reply, with: place, title: title)
    }
}
