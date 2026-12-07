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
    /// (back in the foreground, a share sheet closed), and Undo still
    /// undoes the document's own last step.
    func testARenameElsewhereShowsInTheOpenDocument() throws {
        let open = try open()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "PERSON_1")
        let undoable = try XCTUnwrap(open.model.snapshot.undoStep)
        try open.elsewhere().rename(open.id("PERSON_1"), to: "CLIENT")
        XCTAssertEqual(open.alias(of: "Ann Lee"), "PERSON_1", "not followed yet")
        open.app.takeInChanges()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT")
        XCTAssertTrue(open.model.snapshot.markdown.hasPrefix("CLIENT met"), open.model.snapshot.markdown)
        XCTAssertEqual(open.model.snapshot.undoStep, undoable, "a follow is no step")
        let undone = try open.model.session.undo()
        open.model.applyReview(undone)
        XCTAssertNotNil(undone.redoStep, "Undo undid the document's own step")
        XCTAssertTrue(undone.markdown.hasPrefix("CLIENT met"), "across the follow too: \(undone.markdown)")
    }

    /// A names-list action here shows in the open document at once.
    func testANamesListActionHereShowsAtOnce() throws {
        let open = try open()
        let ann = try open.id("PERSON_1")
        XCTAssertNil(open.app.library.changeNames(of: open.project) { try $0.rename(ann, to: "CLIENT") })
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT")
    }

    /// A Forget elsewhere of a name merged in shows that name's own alias,
    /// and writes no wording back.
    func testAForgetElsewhereOfAMergedInNameShowsItsOwnAlias() throws {
        let open = try open()
        XCTAssertEqual(open.alias(of: "Dee"), "PERSON_2")
        let dee = try open.id("PERSON_3")
        try open.elsewhere().forget(dee, seen: [dee])
        open.app.takeInChanges()
        XCTAssertEqual(open.alias(of: "Dee"), "PERSON_3")
        XCTAssertFalse(open.model.snapshot.markdown.contains("Dee"), open.model.snapshot.markdown)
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
