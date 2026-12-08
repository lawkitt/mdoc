import XCTest
@testable import mdoc

/// A Project's names list (#1599): its rows, and its actions on the
/// Vault's table through the core (#1642), whose rules the core's own
/// tests keep (docs/specs/names.md, The door).
@MainActor
final class ProjectNamesTests: XCTestCase {
    private func row(_ rows: [NameRow], _ id: String) throws -> NameRow {
        try XCTUnwrap(rows.first { $0.id == id })
    }

    /// Desktop's test table: Ann Lee, a person and an organization's
    /// wording; Bob Roe with Dee merged into him.
    private static let sample = [
        NameView(id: "a", alias: "PERSON_1", category: .person, wordings: ["Ann Lee"]),
        NameView(id: "b", alias: "PERSON_2", category: .person, wordings: ["Bob Roe", "B. Roe"]),
        NameView(id: "c", alias: "ORG_1", category: .organization, wordings: ["Acme", "Ann Lee"]),
        NameView(id: "d", alias: "PERSON_3", category: .person, wordings: ["Dee"], mergedInto: "b"),
    ]

    private func sampleRows(inUse: Set<String> = ["a", "b", "d"]) -> [NameRow] {
        NameRow.rows(Self.sample, inUse: inUse)
    }

    // MARK: Rows

    /// One row per group, by the name it shows as; Unused when no document
    /// refers to a name of the group; a duplicate when two groups apart
    /// hold one wording, whatever their categories (Decisions 25, 34, 75).
    func testRowsShowGroupsUnusedNamesAndDuplicates() throws {
        let rows = sampleRows()
        XCTAssertEqual(rows.map(\.id), ["a", "b", "c"])
        let bob = try row(rows, "b")
        XCTAssertEqual(bob.members.map(\.id), ["d"])
        XCTAssertEqual(bob.wordings, ["Bob Roe", "B. Roe", "Dee"])
        XCTAssertFalse(bob.unused)
        XCTAssertFalse(try row(rows, "a").unused)
        XCTAssertTrue(try row(rows, "c").unused)
        XCTAssertEqual(try row(rows, "a").duplicates.map(\.other.id), ["c"], "across categories")
        XCTAssertEqual(try row(rows, "c").duplicates.map(\.wording), ["Ann Lee"])
        XCTAssertTrue(bob.duplicates.isEmpty)

        // A group in use through a merged name only is in use.
        XCTAssertFalse(try row(sampleRows(inUse: ["d"]), "b").unused)
    }

    /// A forgotten name has no row, nor has a name that shows as one; a
    /// loop of links stops (desktop's `shown`).
    func testForgottenNamesLeaveTheList() throws {
        let names = [
            NameView(id: "a", alias: "PERSON_1", category: .person, wordings: [], forgotten: true),
            NameView(id: "b", alias: "PERSON_2", category: .person, wordings: ["Bo"], mergedInto: "a"),
            NameView(id: "c", alias: "PERSON_3", category: .person, wordings: ["Cy"], mergedInto: "c"),
        ]
        let rows = NameRow.rows(names, inUse: [])
        XCTAssertEqual(rows.map(\.id), ["c"], "b shows as forgotten a; c's loop stops at itself")
    }

    /// Search finds a group by any alias or wording of its names, in any
    /// case; groups follow the categories' order, each sorted by alias.
    func testSearchFindsAGroupByAnyOfItsNames() throws {
        let rows = sampleRows()
        let all = NameRow.grouped(rows, matching: "")
        XCTAssertEqual(all.map(\.0), [.person, .organization])
        XCTAssertEqual(all[0].1.map(\.name.alias), ["PERSON_1", "PERSON_2"])
        XCTAssertEqual(NameRow.grouped(rows, matching: "b. roe").flatMap(\.1).map(\.id), ["b"])
        XCTAssertEqual(NameRow.grouped(rows, matching: "PERSON_3").flatMap(\.1).map(\.id), ["b"])
        XCTAssertEqual(NameRow.grouped(rows, matching: "ann lee").flatMap(\.1).map(\.id), ["a", "c"])
        XCTAssertTrue(NameRow.grouped(rows, matching: "zzzz").isEmpty)
    }

    /// A library with no Vault reads no names: the list shows why, and
    /// every action is refused.
    func testAStandInsNamesCantBeRead() {
        let names = NoNames()
        XCTAssertThrowsError(try names.names()) { XCTAssertEqual($0 as? NameRefusal, .storage("The library isn't open.")) }
        XCTAssertEqual(NameRefusal.storage("The library isn't open.").readMessage, "The library isn't open.")
        XCTAssertThrowsError(try names.forget("PERSON_1", seen: ["PERSON_1"]))
    }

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

    /// The list reads the table the review made: every name with its
    /// wordings and link, and the duplicate across categories. The letter
    /// refers to each, so no row shows Unused.
    func testTheListReadsTheVaultsTable() throws {
        let table = try table()
        let names = try table.names.names()
        XCTAssertEqual(names.map(\.alias), ["PERSON_1", "PERSON_2", "PERSON_3", "ORG_1", "ORG_2"])
        XCTAssertEqual(try table.view("PERSON_2").wordings, ["Bob Roe", "B. Roe"])
        XCTAssertEqual(try table.view("PERSON_3").mergedInto, try table.id("PERSON_2"))
        let rows = NameRow.rows(names, inUse: try table.names.namesInUse())
        XCTAssertEqual(rows.map(\.name.alias), ["PERSON_1", "PERSON_2", "ORG_1", "ORG_2"])
        XCTAssertEqual(try row(rows, table.id("PERSON_2")).members.map(\.alias), ["PERSON_3"])
        XCTAssertEqual(try row(rows, table.id("PERSON_1")).duplicates.map(\.other.alias), ["ORG_2"])
        XCTAssertFalse(rows.contains(where: \.unused))
    }

    /// Once no document of the Project refers to a name, its row shows
    /// Unused (Decision 34): here the letter that used them all is deleted.
    func testANameNoDocumentUsesShowsAsUnused() throws {
        let table = try table()
        let library = table.app.library
        XCTAssertFalse(try library.nameRows(of: table.project).get().contains(where: \.unused))
        library.refresh()
        let letter = try XCTUnwrap(library.documents(in: table.project).first?.id)
        try table.library.deleteDocument(letter)
        library.refresh()
        let rows = try library.nameRows(of: table.project).get()
        XCTAssertFalse(rows.isEmpty, "the names stay the Project's")
        XCTAssertTrue(rows.allSatisfy(\.unused))
    }

    /// Each action changes the table, and a refused one comes back as the
    /// list shows it and changes nothing.
    func testTheTablesActionsAndRefusals() throws {
        let table = try table()
        let names = table.names
        let (ann, bob, other) = try (table.id("PERSON_1"), table.id("PERSON_2"), table.id("ORG_2"))
        let before = try names.names()
        XCTAssertThrowsError(try names.rename(other, to: "PERSON_2")) {
            XCTAssertEqual($0 as? NameRefusal, .aliasHeld(alias: "PERSON_2", by: bob))
        }
        XCTAssertThrowsError(try names.rename(other, to: "2nd")) { XCTAssertEqual($0 as? NameRefusal, .invalidAlias) }
        XCTAssertThrowsError(try names.merge(other, into: ann)) {
            XCTAssertEqual($0 as? NameRefusal, .otherCategory(.person))
        }
        XCTAssertEqual(try names.names(), before, "a refusal changes nothing")

        try names.setCategory(other, to: .person)
        XCTAssertEqual(try names.names().first { $0.id == other }?.category, .person)
        try names.merge(other, into: ann)
        XCTAssertEqual(try names.names().first { $0.id == other }?.mergedInto, ann)
        XCTAssertThrowsError(try names.merge(other, into: ann), "merged already") {
            XCTAssertEqual($0 as? NameRefusal, .changed)
        }
        try names.unmerge(other)
        XCTAssertNil(try names.names().first { $0.id == other }?.mergedInto)
        try names.rename(other, to: "CLIENT")
        XCTAssertEqual(try names.names().first { $0.id == other }?.alias, "CLIENT")

        try names.forget(bob, seen: [bob, table.id("PERSON_3")])
        let rows = NameRow.rows(try names.names(), inUse: [])
        XCTAssertFalse(rows.contains { $0.id == bob }, "its row leaves the list")
        XCTAssertEqual(try names.names().first { $0.alias == "PERSON_3" }?.wordings, [], "with its merged names' wordings")
        XCTAssertThrowsError(try names.rename(bob, to: "Bob")) { XCTAssertEqual($0 as? NameRefusal, .changed) }
    }

    /// The core's refusals the list has no words of its own for.
    func testTheCoresOtherRefusals() {
        XCTAssertEqual(NameRefusal(.Gone), .changed, "the Project went: its page closes")
        XCTAssertEqual(NameRefusal(.Store(message: "disk full")), .storage("disk full"))
        XCTAssertEqual(NameRefusal(.OtherCategory(category: .organization)), .otherCategory(.organization))
    }

    /// The list's actions go through `LibraryModel`, which reads the names
    /// again and hands back the refusal.
    func testTheListsActionsReturnTheirRefusal() throws {
        let table = try table()
        let library = table.app.library
        let (ann, bob, other) = try (table.id("PERSON_1"), table.id("PERSON_2"), table.id("ORG_2"))
        XCTAssertEqual(library.changeNames(of: table.project) { try $0.rename(ann, to: "PERSON_2") },
                       .aliasHeld(alias: "PERSON_2", by: bob))
        XCTAssertEqual(library.changeNames(of: table.project) { try $0.merge(other, into: ann) }, .otherCategory(.person))
        XCTAssertNil(library.changeNames(of: table.project) { try $0.setCategory(other, to: .person) })
        XCTAssertNil(library.changeNames(of: table.project) { try $0.merge(other, into: ann) })
        XCTAssertEqual(try library.nameRows(of: table.project).get().map(\.name.alias), ["PERSON_1", "PERSON_2", "ORG_1"])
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
        XCTAssertFalse(try table.view("PERSON_1").forgotten, "nothing asked: nothing erased")
        list.forgetting = row
        XCTAssertFalse(try table.view("PERSON_1").forgotten, "asked: nothing erased yet")
        list.forgetting = nil
        list.forget()
        XCTAssertFalse(try table.view("PERSON_1").forgotten, "dismissed: nothing erased")
        list.forgetting = row
        list.forget()
        XCTAssertTrue(try table.view("PERSON_1").forgotten, "answered: forgotten")
    }

    /// Forget erases the group the list showed when it was asked, or
    /// nothing: another window's change to the group meanwhile refuses it
    /// (ADR 0130), and the list then shows the group as it is.
    func testForgetRefusesAGroupChangedMeanwhile() throws {
        let table = try table()
        let list = NamesListModel(library: table.app.library, projectID: table.project)
        let (bob, dee) = try (table.id("PERSON_2"), table.id("PERSON_3"))
        list.forgetting = try XCTUnwrap(try list.read().get().first { $0.id == bob })
        try table.elsewhere().unmerge(dee)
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
        XCTAssertTrue(try table.view("PERSON_2").forgotten)
        XCTAssertFalse(try table.view("PERSON_3").forgotten, "apart since: not forgotten")
    }

    /// A Forget refused because its name was merged meanwhile says so on
    /// the page: the name's own row is gone, so nothing under it could.
    func testForgetOfANameMergedMeanwhileSaysSoOnThePage() throws {
        let table = try table()
        let list = NamesListModel(library: table.app.library, projectID: table.project)
        let (ann, bob) = try (table.id("PERSON_1"), table.id("PERSON_2"))
        list.forgetting = try XCTUnwrap(try list.read().get().first { $0.id == ann })
        try table.elsewhere().merge(ann, into: bob)
        list.forget()
        XCTAssertTrue(list.changedMeanwhile)
        XCTAssertFalse(try table.view("PERSON_1").forgotten, "nothing erased")
        XCTAssertNil(try list.read().get().first { $0.id == ann }, "its row is gone")
    }

    /// A read of the table that fails shows as an error, not as an empty
    /// or stale list.
    func testAFailedReadShowsAsAnError() throws {
        let table = try table()
        let library = table.app.library
        XCTAssertFalse(try library.nameRows(of: table.project).get().isEmpty)
        let other = try RealCore.make(storage: table.storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
        try other.library.deleteProject(table.project, documents: .deleteDocuments)
        XCTAssertThrowsError(try table.names.names(), "the Project is gone")
        guard case .failure = library.nameRows(of: table.project) else {
            return XCTFail("the list shows the failed read")
        }
    }

    /// A reload that can't read the table shows the error, not the names
    /// read before; the next reload that reads it shows them again.
    func testAFailedReloadShowsAsAnError() throws {
        let table = try table()
        let library = table.app.library
        XCTAssertFalse(try library.nameRows(of: table.project).get().isEmpty, "read once")
        let file = table.storage.vault.appending(path: "names/\(table.project.rawValue).enc")
        let stored = try Data(contentsOf: file)
        try Data("not a table".utf8).write(to: file)
        library.reloadNames(of: table.project)
        guard case .failure = library.nameRows(of: table.project) else {
            return XCTFail("the list shows the failed reload")
        }
        try stored.write(to: file)
        library.reloadNames(of: table.project)
        XCTAssertFalse(try library.nameRows(of: table.project).get().isEmpty, "read again")
    }

    /// What another handle of the Vault changed shows once the list reads
    /// the table again (Decision 35), as the Restore extension's would.
    func testTheListReloadsWhatAnotherHandleChanged() throws {
        let table = try table()
        let ann = try table.id("PERSON_1")
        XCTAssertFalse(try table.names.reload(), "nothing changed elsewhere")
        try table.elsewhere().rename(ann, to: "CLIENT")
        XCTAssertEqual(try table.view("PERSON_1").id, ann, "not read yet")
        table.app.library.reloadNames(of: table.project)
        XCTAssertEqual(try table.app.library.nameRows(of: table.project).get().first?.name.alias, "CLIENT")
        XCTAssertFalse(try table.names.reload(), "read once")
    }

    /// A names list left open reads the table again when mdoc comes back
    /// to the foreground: a rename elsewhere leaves the Vault's manifest as
    /// it was, so only the names' own reload sees it (Decision 35).
    func testAnOpenListReloadsWhenMdocComesBack() throws {
        let table = try table()
        let library = table.app.library
        library.reloadNames(of: table.project)
        try table.elsewhere().rename(table.id("PERSON_1"), to: "CLIENT")
        table.app.takeInChanges()
        XCTAssertEqual(try library.nameRows(of: table.project).get().first?.name.alias, "CLIENT")
    }
}
