import Foundation
import XCTest
@testable import mdoc

/// An open document follows its Project's names (#1696): a rename, merge,
/// Separate or Forget made since, here or through another handle of the
/// Vault, shows in its text, with Undo and its edits as they were.
@MainActor
final class FollowNamesTests: XCTestCase, TextViewHarnessTests {
    /// The names check's letter (`UITestSeed.reviewNames`), saved into its
    /// Project and open on the app: PERSON_1 Ann Lee, PERSON_2 Bob Roe and
    /// B. Roe with PERSON_3 Dee merged into it, ORG_4 Acme, ORG_5 the
    /// second Ann Lee.
    @MainActor
    private struct Open {
        let app: AppModel
        let library: RealLibrary
        let project: ProjectID
        let names: CoreNames
        let storage: MdocStorage
        let model: DocumentViewModel

        func id(_ alias: String) throws -> String {
            try XCTUnwrap(names.names().first { $0.alias == alias }?.id, alias)
        }

        func views(_ ids: [String]) throws -> [NameView] { try names.names().filter { ids.contains($0.id) } }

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
        return Open(app: app, library: library, project: project, names: CoreNames(vault: library.vault, project: project),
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
        try open.elsewhere().rename(open.id("PERSON_1"), to: "CLIENT", seen: open.views([open.id("PERSON_1")]))
        XCTAssertEqual(open.alias(of: "Ann Lee"), "PERSON_1", "not followed yet")
        open.app.takeInChanges()
        let followed = open.model.snapshot
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT_1")
        XCTAssertTrue(followed.markdown.hasPrefix("CLIENT_1 met"), followed.markdown)
        XCTAssertTrue(followed.markdown.hasSuffix(" Noted."), "the typing stays: \(followed.markdown)")
        XCTAssertEqual(followed.undoStep?.kind, typed.kind, "a follow is no step")
        XCTAssertEqual(followed.undoStep?.label, typed.label)
        let undone = try session.undo()
        XCTAssertFalse(undone.markdown.contains("Noted"), "Undo undid the typing: \(undone.markdown)")
        XCTAssertTrue(undone.markdown.hasPrefix("CLIENT_1 met"), "across the follow too: \(undone.markdown)")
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
        try open.elsewhere().forget(bob, seen: open.views([bob, dee]))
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
        let acme = try open.id("ORG_4")
        try open.elsewhere().forget(acme, seen: open.views([acme]))
        open.app.takeInChanges()
        XCTAssertEqual(open.model.snapshot.markdown, text, "a plain Forget leaves the text")
    }

    /// A save that takes a Forget over changes an alias under the typing: the
    /// next keys land where the user sees them, in emoji and Cyrillic too, and
    /// words pasted over the alias stay.
    func testTypingLandsWhereItIsSeenAfterASaveChangedAnAlias() throws {
        for across in [false, true] {
            let open = try open()
            let (bob, dee) = (try open.id("PERSON_2"), try open.id("PERSON_3"))
            try open.elsewhere().rename(bob, to: "LANDLORD", seen: open.views([bob, dee]))
            open.app.takeInChanges()
            let harness = textViewHarness(
                of: open.model, session: open.model.session, library: open.library, rendered: false, editing: true)
            let end = harness.string.length
            change(harness, NSRange(location: end, length: 0), "👩‍⚖️ Ёж.")
            let before = harness.shown
            XCTAssertTrue(before.contains(" and LANDLORD_2 at "), before)
            try open.elsewhere().forget(bob, seen: open.views([bob, dee]))
            try open.model.session.saveChanges()
            XCTAssertEqual(harness.shown, before, "the view has not heard of it")
            XCTAssertNotEqual(coreText(harness), before)
            if across {
                change(harness, harness.string.range(of: "and LANDLORD_2 at"), "pasted")
                XCTAssertTrue(harness.shown.contains(" pasted ORG_4"), harness.shown)
            } else {
                // Two edits in one change of the view.
                let view = harness.view
                for text in ["и", "👍"] {
                    let range = harness.string.range(of: "Ёж")
                    XCTAssertTrue(harness.coordinator.textView(view, shouldChangeTextIn: range, replacementText: "Ёж" + text))
                    view.textStorage.replaceCharacters(in: range, with: "Ёж" + text)
                }
                harness.coordinator.textViewDidChange(view)
                XCTAssertTrue(harness.shown.hasSuffix("👩‍⚖️ Ёж👍и."), harness.shown)
                XCTAssertTrue(harness.shown.contains(" and PERSON_3 at "), harness.shown)
            }
            XCTAssertEqual(coreText(harness), harness.shown)
            XCTAssertNil(open.model.errorMessage)
            open.model.doneEditing()
        }
    }

    /// A Forget elsewhere that leaves the text as it is still ends Adjust
    /// Words on that name, whose draft held its wording; its menu offers
    /// nothing more, and review passes it by (#1732).
    func testAForgetElsewhereEndsAdjustWordsOnThatName() throws {
        let open = try open()
        let acme = try XCTUnwrap(open.model.snapshot.candidates.first { $0.original == "Acme" })
        XCTAssertEqual(acme.state, .replaced)
        open.model.beginFixWords(acme.id)
        XCTAssertNotNil(open.model.wordsFix)
        let text = open.model.snapshot.markdown
        let org = try open.id("ORG_4")
        try open.elsewhere().forget(org, seen: open.views([org]))
        open.app.takeInChanges()
        XCTAssertEqual(open.model.snapshot.markdown, text, "a plain Forget leaves the text")
        XCTAssertNil(open.model.wordsFix)
        XCTAssertFalse(open.model.shownSnapshot.markdown.contains("Acme"))
        let forgotten = try XCTUnwrap(open.model.snapshot.candidates.first { $0.original == "ORG_4" })
        XCTAssertEqual(open.model.actions(for: forgotten), [])
        XCTAssertNil(open.model.reviewOrder.candidate(forgotten.id))
    }

    /// A Forget in the Project's names list also reaches the reply shown here,
    /// which names somebody whose alias the text keeps.
    func testAForgottenNameLeavesTheReplyToo() throws {
        let open = try open()
        _ = try open.model.session.copyForAI()
        XCTAssertTrue(open.model.perform { try open.model.session.restoreReply("ORG_4 agreed.") })
        XCTAssertEqual(open.model.snapshot.reply?.restored.text, "Acme agreed.")
        let acme = try open.id("ORG_4")
        XCTAssertNil(open.app.library.changeNames(of: open.project) { try $0.forget(acme, seen: open.views([acme])) })
        XCTAssertEqual(open.model.snapshot.reply?.restored.text, "ORG_4 agreed.")
    }

    /// Replace N and copy, of a document that another handle wrote meanwhile:
    /// it shows that text and copies nothing.
    func testNothingIsCopiedOfATextNobodySaw() throws {
        let (core, storage) = try Fixture.core()
        self.storage = storage
        let session = try core.library.importDocument(.text("Ann Lee met Bob Roe."), title: "Letter", into: nil)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.propose(["Ann Lee", "Bob Roe"].map { .init(wording: $0, category: .person) })
        try core.library.saveChanges()
        let app = AppModel(
            core: core, storage: storage,
            background: NoBackgroundContinuation(), downloader: FakeModelDownloader(seconds: 0),
            network: FakeNetwork(.wifi), preferences: Fixture.preferences())
        let model = try app.documents.open(session.id)
        XCTAssertEqual(model.snapshot.pendingCount, 2)
        let other = try RealCore.make(storage: storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
        let same = try other.library.session(for: XCTUnwrap(other.library.snapshot().documents.first).id)
        for mention in same.snapshot().candidates {
            _ = try same.decide(mention.id, .keep, scope: .all)
        }
        UIPasteboard.general.string = ""
        model.take(.replaceAndCopy(2))
        XCTAssertEqual(UIPasteboard.general.string ?? "", "")
        XCTAssertNotNil(model.errorMessage)
        XCTAssertEqual(model.snapshot.pendingCount, 0, "it shows the other's text")
    }

    /// In edit mode a follow waits for Done: the keyboard and the link
    /// sheet hold ranges of the text as it was.
    func testAFollowWaitsForDone() throws {
        let open = try open()
        open.model.enterEditMode()
        XCTAssertTrue(open.model.isEditing)
        try open.elsewhere().rename(open.id("PERSON_1"), to: "CLIENT", seen: open.views([open.id("PERSON_1")]))
        open.app.takeInChanges()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "PERSON_1", "not while editing")
        open.model.doneEditing()
        XCTAssertEqual(open.alias(of: "Ann Lee"), "CLIENT_1")
    }

    /// Separate on a card limited to one name: the notice says who the place
    /// is now, though the card has gone on to the next.
    func testTheNoticeNamesWhoWasSeparated() throws {
        let open = try open()
        let dee = try XCTUnwrap(open.model.snapshot.candidates.first { $0.original == "Dee" })
        open.model.beginReview(focus: .identity(dee.identityID))
        open.model.select(dee.id)
        open.model.separate()
        XCTAssertEqual(open.alias(of: "Dee"), "PERSON_3")
        XCTAssertTrue(try XCTUnwrap(open.model.toast).text.contains("PERSON_3"))
    }

    /// A place put under another name by mistake starts with This one,
    /// however the card gets to it: Same as there takes no other place along.
    func testAPlaceChosenByHandStartsWithThisOne() throws {
        let open = try open()
        func candidate(_ words: String) throws -> Candidate {
            try XCTUnwrap(open.model.snapshot.candidates.first { $0.original == words })
        }
        let ann = try candidate("Ann Lee"), bob = try candidate("Bob Roe")
        open.model.select(ann.id)
        open.model.setScope(.this)
        open.model.sameAs(bob.identityID)
        open.model.endReview()
        open.model.select(try candidate("Bob Roe").id)
        XCTAssertEqual(open.model.review.scope, .all)
        var steps = 0
        while open.model.reviewedCandidate?.original != "Ann Lee", steps < 5 {
            open.model.nextMention()
            steps += 1
        }
        XCTAssertEqual(open.model.reviewedCandidate?.original, "Ann Lee")
        XCTAssertEqual(open.model.review.scope, .this)
        open.model.endReview()
        open.model.select(try candidate("Bob Roe").id)
        XCTAssertEqual(open.model.review.scope, .all)
    }
}
