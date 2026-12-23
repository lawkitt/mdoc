import Foundation
import XCTest
@testable import mdoc

/// A Vault where the one place a reply seems to come from is the wrong one
/// (#2032): the reply was to another letter, and restores as `wrong` with
/// the `guessed` Project.
struct WrongGuess {
    let core: Core
    let storage: MdocStorage
    let guessed: ProjectID
    let reply: String
    let wrong: String

    func store() throws -> any ReplyStore {
        try RealCore.replyStore(storage: storage, keys: FixedVaultKeyStore())
    }

    /// Case 1: Bob is `Client` in Lease and Carl is in Harbour, both copied.
    /// Lease is deleted with its letter, and Harbour alone is left.
    static func leaseDeleted() throws -> WrongGuess {
        let (core, storage) = try Fixture.core()
        let lease = try Fixture.createProject("Lease", in: core)
        let harbour = try Fixture.createProject("Harbour", in: core)
        try copied("Bob Hart wrote.", ["Bob Hart": "Client"], into: lease, core)
        try copied("Carl Dunn paid.", ["Carl Dunn": "Client"], into: harbour, core)
        try core.library.deleteProject(lease, documents: .deleteDocuments)
        return WrongGuess(
            core: core, storage: storage, guessed: harbour, reply: "Client wrote.", wrong: "Carl Dunn wrote.")
    }

    /// Case 2: an Unfiled letter says "the Landlord" as a plain word, and
    /// Lease's Frank is `Landlord`.
    static func plainWord() throws -> WrongGuess {
        let (core, storage) = try Fixture.core()
        let lease = try Fixture.createProject("Lease", in: core)
        try copied("Frank Lowe signed.", ["Frank Lowe": "Landlord"], into: lease, core)
        try copied("Bob Hart called the Landlord.", ["Bob Hart": "Tenant"], into: nil, core)
        return WrongGuess(
            core: core, storage: storage, guessed: lease, reply: "The Landlord agreed.",
            wrong: "The Frank Lowe agreed.")
    }

    /// Lease is guessed for `reply`. `changeBeforeTheTap` deletes it and
    /// copies Harbour's Carl under the same alias, so guessing again after
    /// the tap would restore Carl from Harbour, which the user never saw.
    static func anotherPlaceBeforeTheTap() throws -> (guess: WrongGuess, changeBeforeTheTap: () throws -> Void) {
        let (core, storage) = try Fixture.core()
        let lease = try Fixture.createProject("Lease", in: core)
        let harbour = try Fixture.createProject("Harbour", in: core)
        try copied("Bob Hart wrote.", ["Bob Hart": "Client"], into: lease, core)
        let guess = WrongGuess(
            core: core, storage: storage, guessed: lease, reply: "Client agreed.", wrong: "Carl Dunn agreed.")
        return (guess, {
            try core.library.deleteProject(lease, documents: .deleteDocuments)
            try copied("Carl Dunn paid.", ["Carl Dunn": "Client"], into: harbour, core)
            XCTAssertEqual(try guess.store().sentFrom(guess.reply), [.project(harbour)], "another guess now")
        })
    }

    /// A letter whose `names` are replaced with their aliases, copied for AI.
    @discardableResult
    static func copied(
        _ text: String, _ names: [String: String], into project: ProjectID?, title: String = "Letter", _ core: Core
    ) throws -> DocumentID {
        let session = try core.library.importDocument(.text(text), title: title, into: project)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.propose(names.keys.map { SampleDocument.Name(wording: $0, category: .person) })
        for (name, alias) in names {
            let found = try XCTUnwrap(session.snapshot().candidates.first { $0.original == name })
            _ = try session.rename(found.id, scope: .all, to: alias)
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
