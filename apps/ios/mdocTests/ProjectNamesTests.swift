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

    /// The real core's names, until #1642: one row per alias the mapping
    /// exports, each in use, every action refused.
    func testTheRealCoresNamesAreReadOnly() throws {
        let names = ReadOnlyNames([
            ProjectNameRow(alias: "PERSON_1", category: .person, originals: ["Ann Lee"]),
            ProjectNameRow(alias: "PERSON_1", category: .person, originals: ["A. Lee", "Ann Lee"]),
            ProjectNameRow(alias: "ORG_1", category: .organization, originals: ["Harbour Ltd"]),
        ])
        let rows = NameRow.rows(names.names(), inUse: names.namesInUse())
        XCTAssertEqual(rows.map(\.name.alias), ["PERSON_1", "ORG_1"])
        XCTAssertEqual(rows[0].wordings, ["Ann Lee", "A. Lee"])
        XCTAssertFalse(rows.contains { $0.unused || !$0.duplicates.isEmpty })
        XCTAssertFalse(names.canChange)
        XCTAssertThrowsError(try names.rename("PERSON_1", to: "Client")) { XCTAssertEqual($0 as? NameRefusal, .readOnly) }
        XCTAssertThrowsError(try names.forget("PERSON_1")) { XCTAssertEqual($0 as? NameRefusal, .readOnly) }
    }

    /// The real core's names come from the details the page read already
    /// (#1653), and building them is linear: thousands of aliases, each
    /// held by several rows, read at once.
    func testTheRealCoresNamesAreReadOnceAndLinearly() throws {
        let seeded = try Fixture.seeded()
        let library = Fixture.app(seeded).library
        let read = ProjectDetails(
            names: [ProjectNameRow(alias: "PERSON_9", category: .person, originals: ["Read once"])], always: [], never: [])
        XCTAssertEqual(library.names(of: seeded.ellison, details: read).names().map(\.alias), ["PERSON_9"])

        let many = (1...20_000).flatMap { number in
            (1...3).map { ProjectNameRow(alias: "PERSON_\(number)", category: .person, originals: ["Name \(number)", "N\($0)"]) }
        }
        let started = Date()
        let names = ReadOnlyNames(many)
        XCTAssertLessThan(Date().timeIntervalSince(started), 2, "linear in the names")
        XCTAssertEqual(names.names().count, 20_000)
        XCTAssertEqual(names.names()[0].wordings, ["Name 1", "N1", "N2", "N3"])
    }

    // MARK: On the Vault's table (#1642)

    /// A Project whose letter is reviewed into the Vault's table, as the
    /// UI suite's is (`UITestSeed.reviewNames`), and its names by alias.
    private struct Table {
        let app: AppModel
        let project: ProjectID
        let names: CoreNames
        let storage: MdocStorage

        func id(_ alias: String) throws -> String {
            try XCTUnwrap(names.names().first { $0.alias == alias }?.id, alias)
        }

        func view(_ alias: String) throws -> NameView {
            try XCTUnwrap(names.names().first { $0.alias == alias }, alias)
        }
    }

    private func table() throws -> Table {
        let (core, storage) = try Fixture.core()
        let library = try XCTUnwrap(core.library as? RealLibrary)
        library.useTableNames()
        let project = try Fixture.createProject(UITestSeed.namesProject, in: core)
        let session = try library.importDocument(.text(UITestSeed.namesLetter), title: "Names letter", into: project)
        _ = try session.recognize(observer: TestObserver())
        try UITestSeed.reviewNames(session)
        try library.saveChanges()
        let app = AppModel(
            core: core, storage: storage,
            background: NoBackgroundContinuation(), downloader: FakeModelDownloader(seconds: 0),
            network: FakeNetwork(.wifi), preferences: Fixture.preferences())
        return Table(app: app, project: project, names: CoreNames(vault: library.vault, project: project), storage: storage)
    }

    /// The list reads the table the review made: every name with its
    /// wordings and link, and the duplicate across categories. Which names
    /// a document refers to is recorded with #1622, so until then no row
    /// shows Unused.
    func testTheListReadsTheVaultsTable() throws {
        let table = try table()
        XCTAssertTrue(table.names.canChange)
        let names = table.names.names()
        XCTAssertEqual(names.map(\.alias), ["PERSON_1", "PERSON_2", "PERSON_3", "ORG_1", "ORG_2"])
        XCTAssertEqual(try table.view("PERSON_2").wordings, ["Bob Roe", "B. Roe"])
        XCTAssertEqual(try table.view("PERSON_3").mergedInto, try table.id("PERSON_2"))
        let rows = NameRow.rows(names, inUse: table.names.namesInUse())
        XCTAssertEqual(rows.map(\.name.alias), ["PERSON_1", "PERSON_2", "ORG_1", "ORG_2"])
        XCTAssertEqual(try row(rows, table.id("PERSON_2")).members.map(\.alias), ["PERSON_3"])
        XCTAssertEqual(try row(rows, table.id("PERSON_1")).duplicates.map(\.other.alias), ["ORG_2"])
        XCTAssertFalse(rows.contains(where: \.unused), "until #1622")
    }

    /// Each action changes the table, and a refused one comes back as the
    /// list shows it and changes nothing.
    func testTheTablesActionsAndRefusals() throws {
        let table = try table()
        let names = table.names
        let (ann, bob, other) = try (table.id("PERSON_1"), table.id("PERSON_2"), table.id("ORG_2"))
        let before = names.names()
        XCTAssertThrowsError(try names.rename(other, to: "PERSON_2")) {
            XCTAssertEqual($0 as? NameRefusal, .aliasHeld(alias: "PERSON_2", by: bob))
        }
        XCTAssertThrowsError(try names.rename(other, to: "2nd")) { XCTAssertEqual($0 as? NameRefusal, .invalidAlias) }
        XCTAssertThrowsError(try names.merge(other, into: ann)) {
            XCTAssertEqual($0 as? NameRefusal, .otherCategory(.person))
        }
        XCTAssertEqual(names.names(), before, "a refusal changes nothing")

        try names.setCategory(other, to: .person)
        XCTAssertEqual(names.names().first { $0.id == other }?.category, .person)
        try names.merge(other, into: ann)
        XCTAssertEqual(names.names().first { $0.id == other }?.mergedInto, ann)
        XCTAssertThrowsError(try names.merge(other, into: ann), "merged already") {
            XCTAssertEqual($0 as? NameRefusal, .changed)
        }
        try names.unmerge(other)
        XCTAssertNil(names.names().first { $0.id == other }?.mergedInto)
        try names.rename(other, to: "CLIENT")
        XCTAssertEqual(names.names().first { $0.id == other }?.alias, "CLIENT")

        try names.forget(bob)
        let rows = NameRow.rows(names.names(), inUse: [])
        XCTAssertFalse(rows.contains { $0.id == bob }, "its row leaves the list")
        XCTAssertEqual(names.names().first { $0.alias == "PERSON_3" }?.wordings, [], "with its merged names' wordings")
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
        XCTAssertTrue(library.names(of: table.project).canChange)
        XCTAssertEqual(library.changeNames(of: table.project) { try $0.rename(ann, to: "PERSON_2") },
                       .aliasHeld(alias: "PERSON_2", by: bob))
        XCTAssertEqual(library.changeNames(of: table.project) { try $0.merge(other, into: ann) }, .otherCategory(.person))
        XCTAssertNil(library.changeNames(of: table.project) { try $0.setCategory(other, to: .person) })
        XCTAssertNil(library.changeNames(of: table.project) { try $0.merge(other, into: ann) })
        XCTAssertEqual(library.nameRows(of: table.project).map(\.name.alias), ["PERSON_1", "PERSON_2", "ORG_1"])
    }

    /// What another handle of the Vault changed shows once the list reads
    /// the table again (Decision 35), as the Restore extension's would.
    func testTheListReloadsWhatAnotherHandleChanged() throws {
        let table = try table()
        let ann = try table.id("PERSON_1")
        XCTAssertFalse(table.names.reload(), "nothing changed elsewhere")
        let other = try RealCore.make(storage: table.storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
        let otherLibrary = try XCTUnwrap(other.library as? RealLibrary)
        try CoreNames(vault: otherLibrary.vault, project: table.project).rename(ann, to: "CLIENT")
        XCTAssertEqual(try table.view("PERSON_1").id, ann, "not read yet")
        table.app.library.reloadNames(of: table.project)
        XCTAssertEqual(table.app.library.nameRows(of: table.project).first?.name.alias, "CLIENT")
        XCTAssertFalse(table.names.reload(), "read once")
    }

    /// A names list left open reads the table again when mdoc comes back
    /// to the foreground: a rename elsewhere leaves the Vault's manifest as
    /// it was, so only the names' own reload sees it (Decision 35).
    func testAnOpenListReloadsWhenMdocComesBack() throws {
        let table = try table()
        let library = table.app.library
        library.reloadNames(of: table.project)
        let other = try RealCore.make(storage: table.storage, keys: FixedVaultKeyStore(), physicalMemory: Fixture.belowFloor)
        let otherLibrary = try XCTUnwrap(other.library as? RealLibrary)
        try CoreNames(vault: otherLibrary.vault, project: table.project).rename(table.id("PERSON_1"), to: "CLIENT")
        table.app.takeInChanges()
        XCTAssertEqual(library.nameRows(of: table.project).first?.name.alias, "CLIENT")
    }
}
