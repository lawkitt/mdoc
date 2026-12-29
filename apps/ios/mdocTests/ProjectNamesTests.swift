import XCTest
@testable import mdoc

/// A Project's names list (#1599): Forget erases a name's mapping only
/// once asked, and only the group the list showed (#1642). The core's own
/// tests keep the rules (docs/specs/names.md).
@MainActor
final class ProjectNamesTests: XCTestCase {

    // MARK: On the Vault's table (#1642)

    /// A Project whose letter is reviewed into the Vault's table, as the
    /// UI suite's is (`UITestSeed.reviewNames`), and its names by alias.
    private struct Table {
        let app: AppModel
        let project: ProjectID
        let names: CoreNames
        let storage: MdocStorage
        let library: RealLibrary

        func id(_ alias: String) throws -> String {
            try XCTUnwrap(names.names().first { $0.alias == alias }?.id, alias)
        }

        func view(_ alias: String) throws -> NameView {
            try XCTUnwrap(names.names().first { $0.alias == alias }, alias)
        }

        func knows(_ alias: String) throws -> Bool { try names.names().contains { $0.alias == alias } }

        /// Another handle of the Vault, as the Restore extension's or
        /// another window's.
        func elsewhere() throws -> CoreNames {
            let other = try RealCore.make(storage: storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
            return CoreNames(vault: try XCTUnwrap(other.library as? RealLibrary).vault, project: project)
        }
    }

    private func table() throws -> Table {
        let (core, storage) = try Fixture.core()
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
        return Table(app: app, project: project, names: CoreNames(vault: library.vault, project: project), storage: storage,
                     library: library)
    }

    /// Forget asks before it erases a name's mapping: the row's Forget
    /// identity… only sets the question, a dismissed question erases
    /// nothing, and only its Forget Identity forgets.
    func testForgetErasesOnlyOnceItsQuestionIsAnswered() throws {
        let table = try table()
        let list = NamesListModel(library: table.app.library, projectID: table.project)
        let ann = try table.id("PERSON_1")
        let row = try XCTUnwrap(try list.read().get().first { $0.id == ann })
        list.forget()
        XCTAssertTrue(try table.knows("PERSON_1"), "nothing asked: nothing erased")
        list.forgetting = row
        XCTAssertTrue(try table.knows("PERSON_1"), "asked: nothing erased yet")
        list.forgetting = nil
        list.forget()
        XCTAssertTrue(try table.knows("PERSON_1"), "dismissed: nothing erased")
        list.forgetting = row
        list.forget()
        XCTAssertFalse(try table.knows("PERSON_1"), "answered: forgotten")
    }

    /// Forget erases the group the list showed when it was asked, or
    /// nothing: another window's change to the group meanwhile refuses it
    /// (ADR 0130), and the list then shows the group as it is.
    func testForgetRefusesAGroupChangedMeanwhile() throws {
        let table = try table()
        let list = NamesListModel(library: table.app.library, projectID: table.project)
        let (bob, dee) = try (table.id("PERSON_2"), table.id("PERSON_3"))
        list.forgetting = try XCTUnwrap(try list.read().get().first { $0.id == bob })
        try table.elsewhere().separate(dee, seen: XCTUnwrap(list.forgetting).names)
        list.forget()
        XCTAssertTrue(list.changedMeanwhile, "said on the page")
        XCTAssertTrue(list.refusals.isEmpty)
        XCTAssertEqual(try table.view("PERSON_2").wordings, ["Bob Roe", "B. Roe"], "nothing erased")
        XCTAssertEqual(try table.view("PERSON_3").wordings, ["Dee"])
        let now = try XCTUnwrap(try list.read().get().first { $0.id == bob })
        XCTAssertTrue(now.members.isEmpty, "the group as it is now")

        list.changedMeanwhile = false
        list.forgetting = now
        list.forget()
        XCTAssertFalse(list.changedMeanwhile)
        XCTAssertFalse(try table.knows("PERSON_2"))
        XCTAssertTrue(try table.knows("PERSON_3"), "apart since: not forgotten")
    }

    /// Same as… offers the names of the category, found by their words, or by
    /// a number; the one chosen and the row are one, and Separate undoes it.
    func testSameAsMakesTwoNamesWithoutACommonWordOne() throws {
        let table = try table()
        let list = NamesListModel(library: table.app.library, projectID: table.project)
        let rows = try list.read().get()
        let (ann, bob) = try (table.id("PERSON_1"), table.id("PERSON_2"))
        let row = try XCTUnwrap(rows.first { $0.id == ann })
        let others = row.others(in: rows)
        XCTAssertEqual(others.map(\.id), [bob], "neither itself, a merged one, an organization nor one without words")
        let empty = try XCTUnwrap(rows.first { $0.wordings.isEmpty })
        XCTAssertTrue(empty.others(in: rows).isEmpty, "nobody knows whose it is")
        XCTAssertEqual(["roe", "2", "per"].map(others[0].found), [true, true, false])
        list.merge(row, with: others[0].names)
        XCTAssertEqual(try table.view("PERSON_1").mergedInto, bob)
        let one = try XCTUnwrap(try list.read().get().first { $0.id == bob })
        list.act(on: one, .separate(try table.view("PERSON_1")))
        XCTAssertNil(try table.view("PERSON_1").mergedInto)
    }
}
