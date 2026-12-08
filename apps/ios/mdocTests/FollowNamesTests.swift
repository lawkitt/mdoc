import Foundation
import XCTest
@testable import mdoc

/// An open document follows its Project's names (#1696): a rename, merge,
/// Unmerge or Forget made since, here or through another handle of the
/// Vault, shows in its text, with Undo and its edits as they were.
@MainActor
final class FollowNamesTests: XCTestCase {
    /// The names check's letter (`UITestSeed.reviewNames`), saved into its
    /// Project and open on the app: PERSON_1 Ann Lee, PERSON_2 Bob Roe and
    /// B. Roe with PERSON_3 Dee merged into it, ORG_1 Acme, ORG_2 the
    /// second Ann Lee.
    @MainActor
    private struct Open {
        let app: AppModel
        let project: ProjectID
        let names: CoreNames
        let storage: MdocStorage
        let model: DocumentViewModel

        func id(_ alias: String) throws -> String {
            try XCTUnwrap(names.names().first { $0.alias == alias }?.id, alias)
        }

        /// Another handle of the Vault, as the Restore extension's.
        func elsewhere() throws -> CoreNames {
            let other = try RealCore.make(storage: storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
            return CoreNames(vault: try XCTUnwrap(other.library as? RealLibrary).vault, project: project)
        }

        func alias(of wording: String) -> String? {
            model.snapshot.candidates.first { $0.original == wording }?.alias
        }
    }

    nonisolated(unsafe) private var storage: MdocStorage?

    override func tearDown() {
        if let storage { try? FileManager.default.removeItem(at: storage.root) }
    }

    private func open() throws -> Open {
        let (core, storage) = try Fixture.core()
        self.storage = storage
        let library = try XCTUnwrap(core.library as? RealLibrary)
        let project = try Fixture.createProject(UITestSeed.namesProject, in: core)
        let session = try library.importDocument(.text(UITestSeed.namesLetter), title: "Names letter", into: project)
        _ = try session.recognize(observer: TestObserver())
        try UITestSeed.reviewNames(session)
        try library.saveChanges()
        let app = AppModel(
            core: core, storage: storage,
            background: NoBackgroundContinuation(), downloader: FakeModelDownloader(seconds: 0),
            network: FakeNetwork(.wifi), preferences: Fixture.preferences())
        let model = try app.documents.open(session.id)
        return Open(app: app, project: project, names: CoreNames(vault: library.vault, project: project),
                    storage: storage, model: model)
    }

    /// A rename through another handle shows once mdoc takes in changes
    /// (back in the foreground, a share sheet closed). Typing not saved
    /// yet stays, and Undo still undoes it, across the follow.
    func testARenameElsewhereShowsInTheOpenDocument() throws {
        let open = try open()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "PERSON_1")
        let session = open.model.session
        let end = session.snapshot().markdown.utf8.count
        _ = try session.type(SourceRange(start: end, end: end), " Noted.")
        session.endTyping()
        open.model.refresh()
        let typed = try XCTUnwrap(open.model.snapshot.undoStep)
        try open.elsewhere().rename(open.id("PERSON_1"), to: "CLIENT")
        XCTAssertEqual(open.alias(of: "Ann Lee"), "PERSON_1", "not followed yet")
        open.app.takeInChanges()
        let followed = open.model.snapshot
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT")
        XCTAssertTrue(followed.markdown.hasPrefix("CLIENT met"), followed.markdown)
        XCTAssertTrue(followed.markdown.hasSuffix(" Noted."), "the typing stays: \(followed.markdown)")
        XCTAssertEqual(followed.undoStep?.kind, typed.kind, "a follow is no step")
        XCTAssertEqual(followed.undoStep?.label, typed.label)
        let undone = try session.undo()
        XCTAssertFalse(undone.markdown.contains("Noted"), "Undo undid the typing: \(undone.markdown)")
        XCTAssertTrue(undone.markdown.hasPrefix("CLIENT met"), "across the follow too: \(undone.markdown)")
    }

    /// A names-list action here shows in the open document at once.
    func testANamesListActionHereShowsAtOnce() throws {
        let open = try open()
        let ann = try open.id("PERSON_1")
        XCTAssertNil(open.app.library.changeNames(of: open.project) { try $0.rename(ann, to: "CLIENT") })
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT")
    }

    /// A Forget elsewhere of a group (its root, as the names list asks it)
    /// shows each of its names' own alias, Dee merged in included, and
    /// writes no wording back, its menus included, which name each by its
    /// alias (#1732); a Forget of a name in no group leaves the text as it
    /// is.
    func testAForgetElsewhereShowsEachNamesOwnAlias() throws {
        let open = try open()
        XCTAssertEqual(open.alias(of: "Dee"), "PERSON_2")
        let (bob, dee) = (try open.id("PERSON_2"), try open.id("PERSON_3"))
        try open.elsewhere().forget(bob, seen: [bob, dee])
        open.app.takeInChanges()
        XCTAssertEqual(open.alias(of: "PERSON_3"), "PERSON_3")
        XCTAssertEqual(open.alias(of: "PERSON_2"), "PERSON_2")
        let originals = open.model.snapshot.candidates.map(\.original)
        for wording in ["Dee", "Bob Roe", "B. Roe"] {
            XCTAssertFalse(originals.contains(wording), "\(originals)")
        }
        let text = open.model.snapshot.markdown
        for wording in ["Dee", "Bob Roe", "B. Roe"] {
            XCTAssertFalse(text.contains(wording), text)
        }
        let acme = try open.id("ORG_1")
        try open.elsewhere().forget(acme, seen: [acme])
        open.app.takeInChanges()
        XCTAssertEqual(open.model.snapshot.markdown, text, "a plain Forget leaves the text")
    }

    /// A Forget elsewhere that leaves the text as it is still ends Adjust
    /// Words on that name, whose draft held its wording; its menu offers
    /// it no more: a forgotten name has no words to adjust (#1732).
    func testAForgetElsewhereEndsAdjustWordsOnThatName() throws {
        let open = try open()
        let acme = try XCTUnwrap(open.model.snapshot.candidates.first { $0.original == "Acme" })
        XCTAssertEqual(acme.state, .replaced)
        open.model.beginFixWords(acme.id)
        XCTAssertNotNil(open.model.wordsFix)
        let text = open.model.snapshot.markdown
        let org = try open.id("ORG_1")
        try open.elsewhere().forget(org, seen: [org])
        open.app.takeInChanges()
        XCTAssertEqual(open.model.snapshot.markdown, text, "a plain Forget leaves the text")
        XCTAssertNil(open.model.wordsFix)
        XCTAssertFalse(open.model.shownSnapshot.markdown.contains("Acme"))
        let forgotten = try XCTUnwrap(open.model.snapshot.candidate(acme.id))
        XCTAssertEqual(forgotten.original, "ORG_1")
        XCTAssertFalse(open.model.actions(for: forgotten).contains(.fixWords))
    }

    /// A rename from another open document's review reaches this one
    /// (ADR 0134).
    func testARenameInAnotherDocumentShowsHere() throws {
        let open = try open()
        let other = try open.app.library.importDocument(
            PendingImport(source: .text("Bob Roe called."), suggestedTitle: "Call"), title: "Call", into: open.project)
        _ = try other.recognize(observer: TestObserver())
        _ = try other.propose([.init(wording: "Bob Roe", category: .person)])
        let replaced = try other.replaceAllPending()
        XCTAssertEqual(replaced.candidates.first?.alias, "PERSON_2", "the Project's name")
        let call = try open.app.documents.open(other.id)
        let bob = try XCTUnwrap(call.snapshot.candidates.first?.id)
        XCTAssertTrue(call.perform { try call.session.rename(bob, scope: .all, to: "CLIENT") })
        XCTAssertEqual(open.alias(of: "Bob Roe"), "CLIENT")
    }

    /// In edit mode a follow waits for Done: the keyboard and the link
    /// sheet hold ranges of the text as it was.
    func testAFollowWaitsForDone() throws {
        let open = try open()
        open.model.enterEditMode()
        XCTAssertTrue(open.model.isEditing)
        try open.elsewhere().rename(open.id("PERSON_1"), to: "CLIENT")
        open.app.takeInChanges()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "PERSON_1", "not while editing")
        open.model.doneEditing()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT")
    }

    /// A document screen that shows again follows a change made while it
    /// didn't.
    func testADocumentThatShowsAgainFollows() throws {
        let open = try open()
        try open.elsewhere().rename(open.id("PERSON_1"), to: "CLIENT")
        open.model.followNames()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT")
        open.model.followNames()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT", "once only")
    }
}
