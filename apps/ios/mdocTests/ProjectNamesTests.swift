import XCTest
@testable import mdoc

/// A Project's names list (#1599): its rows, and the names spec's rules
/// for the door as the stand-in keeps them (docs/specs/names.md, The
/// door), until #1642 puts the list on the Vault's table.
@MainActor
final class ProjectNamesTests: XCTestCase {
    private func row(_ rows: [NameRow], _ id: String) throws -> NameRow {
        try XCTUnwrap(rows.first { $0.id == id })
    }

    private func rows(_ names: StandInNames) -> [NameRow] {
        NameRow.rows(names.names(), inUse: names.namesInUse())
    }

    private func view(_ names: StandInNames, _ id: String) throws -> NameView {
        try XCTUnwrap(names.names().first { $0.id == id })
    }

    // MARK: Rows

    /// One row per group, by the name it shows as; Unused when no document
    /// refers to a name of the group; a duplicate when two groups apart
    /// hold one wording, whatever their categories (Decisions 25, 34, 75).
    func testRowsShowGroupsUnusedNamesAndDuplicates() throws {
        let names = StandInNames.sample()
        let rows = rows(names)
        XCTAssertEqual(rows.map(\.id), ["ann", "mia", "lee", "harbour"])
        let mia = try row(rows, "mia")
        XCTAssertEqual(mia.members.map(\.id), ["fox"])
        XCTAssertEqual(mia.wordings, ["Mia Fox", "M. Fox"])
        XCTAssertFalse(mia.unused)
        XCTAssertTrue(try row(rows, "lee").unused)
        XCTAssertTrue(try row(rows, "harbour").unused)
        XCTAssertEqual(try row(rows, "ann").duplicates.map(\.other.id), ["lee"])
        XCTAssertEqual(try row(rows, "lee").duplicates.map(\.wording), ["Ann Lee"])
        XCTAssertTrue(try row(rows, "harbour").duplicates.isEmpty)

        // A group in use through a merged name only is in use.
        let used = NameRow.rows(names.names(), inUse: ["fox"])
        XCTAssertFalse(try row(used, "mia").unused)
    }

    /// A forgotten name has no row and no wording; a name merged into a
    /// forgotten one shows as itself (desktop's `shown`).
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
        let rows = rows(StandInNames.sample())
        let all = NameRow.grouped(rows, matching: "")
        XCTAssertEqual(all.map(\.0), [.person, .organization])
        XCTAssertEqual(all[0].1.map(\.name.alias), ["PERSON_1", "PERSON_2", "PERSON_4"])
        XCTAssertEqual(NameRow.grouped(rows, matching: "m. fox").flatMap(\.1).map(\.id), ["mia"])
        XCTAssertEqual(NameRow.grouped(rows, matching: "PERSON_3").flatMap(\.1).map(\.id), ["mia"])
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

    // MARK: The door's rules

    /// Rename: an alias another name holds or held is refused (Decision
    /// 27); its own earlier alias comes back; an invalid one is refused.
    func testRenameRefusesAnAliasHeldNowOrBefore() throws {
        let names = StandInNames.sample()
        XCTAssertThrowsError(try names.rename("ann", to: "PERSON_2")) {
            XCTAssertEqual($0 as? NameRefusal, .aliasHeld(alias: "PERSON_2", by: "mia"))
        }
        try names.rename("mia", to: "Client")
        XCTAssertThrowsError(try names.rename("ann", to: "PERSON_2"), "held before still counts") {
            XCTAssertEqual($0 as? NameRefusal, .aliasHeld(alias: "PERSON_2", by: "mia"))
        }
        try names.rename("mia", to: "PERSON_2")
        XCTAssertEqual(try view(names, "mia").alias, "PERSON_2", "its own earlier alias, taken back")
        for alias in ["2nd", "Ann Lee", "Client_", "", String(repeating: "a", count: 129)] {
            XCTAssertThrowsError(try names.rename("ann", to: alias), alias) {
                XCTAssertEqual($0 as? NameRefusal, .invalidAlias)
            }
        }
        XCTAssertEqual(try view(names, "ann").alias, "PERSON_1", "a refusal changes nothing")
        XCTAssertNoThrow(try names.rename("ann", to: "PERSON_1"), "its own alias")
    }

    /// Merge: the duplicate joins the row's group; across categories it is
    /// refused with theirs until one changes (Decision 48); Unmerge takes
    /// the link back.
    func testMergeAndUnmerge() throws {
        let names = StandInNames.sample()
        try names.merge("lee", into: "ann")
        var rows = self.rows(names)
        XCTAssertEqual(try row(rows, "ann").members.map(\.id), ["lee"])
        XCTAssertFalse(try row(rows, "ann").unused)
        XCTAssertTrue(try row(rows, "ann").duplicates.isEmpty, "one group now")
        XCTAssertThrowsError(try names.merge("lee", into: "mia")) { XCTAssertEqual($0 as? NameRefusal, .changed) }
        XCTAssertThrowsError(try names.merge("ann", into: "lee"), "in one group already") {
            XCTAssertEqual($0 as? NameRefusal, .changed)
        }

        XCTAssertThrowsError(try names.merge("harbour", into: "mia")) {
            XCTAssertEqual($0 as? NameRefusal, .otherCategory(.person))
        }
        try names.setCategory("harbour", to: .person)
        XCTAssertEqual(try view(names, "harbour").alias, "PERSON_5", "a new alias of that category")
        try names.merge("harbour", into: "mia")
        XCTAssertEqual(try row(self.rows(names), "mia").members.map(\.id), ["fox", "harbour"])

        try names.unmerge("lee")
        rows = self.rows(names)
        XCTAssertEqual(rows.map(\.id), ["ann", "mia", "lee"])
        XCTAssertThrowsError(try names.unmerge("lee")) { XCTAssertEqual($0 as? NameRefusal, .changed) }
    }

    /// A category change moves the whole group; a generated alias takes its
    /// last earlier one of that category, a custom one stays.
    func testSetCategoryMovesTheGroup() throws {
        let names = StandInNames.sample()
        try names.rename("fox", to: "Fox")
        try names.setCategory("fox", to: .organization)
        XCTAssertEqual(try view(names, "mia").category, .organization)
        XCTAssertEqual(try view(names, "mia").alias, "ORG_2")
        XCTAssertEqual(try view(names, "fox").alias, "Fox", "a custom alias stays")
        try names.setCategory("mia", to: .person)
        XCTAssertEqual(try view(names, "mia").alias, "PERSON_2", "its earlier alias of that category")
    }

    /// Forget erases the wordings of the name and of each name merged into
    /// it; its row leaves the list, and the forgotten name refuses actions.
    func testForgetErasesTheGroupsWordings() throws {
        let names = StandInNames.sample()
        try names.forget("mia")
        XCTAssertEqual(rows(names).map(\.id), ["ann", "lee", "harbour"])
        XCTAssertEqual(try view(names, "fox").wordings, [])
        XCTAssertEqual(try view(names, "mia").alias, "PERSON_2", "ids and aliases stay")
        XCTAssertThrowsError(try names.rename("mia", to: "Mia")) { XCTAssertEqual($0 as? NameRefusal, .changed) }
        XCTAssertThrowsError(try names.rename("ann", to: "PERSON_2")) {
            XCTAssertEqual($0 as? NameRefusal, .aliasHeld(alias: "PERSON_2", by: "mia"))
        }
    }

    /// The list's actions go through `LibraryModel`, which reads the names
    /// again and hands back the refusal.
    func testTheListsActionsReturnTheirRefusal() throws {
        let seeded = try Fixture.seeded()
        let library = Fixture.app(seeded).library
        library.standInNames[seeded.harbour] = StandInNames.sample()
        XCTAssertTrue(library.names(of: seeded.harbour).canChange)
        XCTAssertEqual(library.changeNames(of: seeded.harbour) { try $0.rename("ann", to: "PERSON_2") },
                       .aliasHeld(alias: "PERSON_2", by: "mia"))
        XCTAssertNil(library.changeNames(of: seeded.harbour) { try $0.merge("lee", into: "ann") })
        XCTAssertEqual(library.nameRows(of: seeded.harbour).map(\.id), ["ann", "mia", "harbour"])
        XCTAssertFalse(library.names(of: seeded.ellison).canChange, "only that Project's names stand in")
    }
}
