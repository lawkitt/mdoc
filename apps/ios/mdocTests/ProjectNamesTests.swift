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
        let used = NameRow.rows(names.names(), inUse: ["d"])
        XCTAssertFalse(try row(used, "b").unused)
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
        let rows = rows(StandInNames.sample())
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

    // MARK: The door's rules

    /// Rename: an alias another name holds or held is refused (Decision
    /// 27); its own earlier alias comes back; an invalid one is refused.
    func testRenameRefusesAnAliasHeldNowOrBefore() throws {
        let names = StandInNames.sample()
        XCTAssertThrowsError(try names.rename("a", to: "PERSON_2")) {
            XCTAssertEqual($0 as? NameRefusal, .aliasHeld(alias: "PERSON_2", by: "b"))
        }
        try names.rename("b", to: "Client")
        XCTAssertThrowsError(try names.rename("a", to: "PERSON_2"), "held before still counts") {
            XCTAssertEqual($0 as? NameRefusal, .aliasHeld(alias: "PERSON_2", by: "b"))
        }
        try names.rename("b", to: "PERSON_2")
        XCTAssertEqual(try view(names, "b").alias, "PERSON_2", "its own earlier alias, taken back")
        for alias in ["2nd", "Ann Lee", "Client_", "", String(repeating: "a", count: 129)] {
            XCTAssertThrowsError(try names.rename("a", to: alias), alias) {
                XCTAssertEqual($0 as? NameRefusal, .invalidAlias)
            }
        }
        XCTAssertEqual(try view(names, "a").alias, "PERSON_1", "a refusal changes nothing")
        XCTAssertNoThrow(try names.rename("a", to: "PERSON_1"), "its own alias")
    }

    /// Merge across categories is refused with theirs until one changes
    /// (Decision 48); then the duplicate joins the group. Unmerge takes a
    /// link back.
    func testMergeAndUnmerge() throws {
        let names = StandInNames.sample()
        XCTAssertThrowsError(try names.merge("c", into: "a")) {
            XCTAssertEqual($0 as? NameRefusal, .otherCategory(.person))
        }
        try names.setCategory("c", to: .person)
        XCTAssertEqual(try view(names, "c").alias, "PERSON_4", "a new alias of that category")
        try names.merge("c", into: "a")
        var rows = self.rows(names)
        let ann = try row(rows, "a")
        XCTAssertEqual(ann.members.map(\.id), ["c"])
        XCTAssertFalse(ann.unused)
        XCTAssertTrue(ann.duplicates.isEmpty, "one group now")
        XCTAssertThrowsError(try names.merge("c", into: "b"), "merged already") {
            XCTAssertEqual($0 as? NameRefusal, .changed)
        }
        XCTAssertThrowsError(try names.merge("a", into: "c"), "in one group already") {
            XCTAssertEqual($0 as? NameRefusal, .changed)
        }

        try names.unmerge("d")
        rows = self.rows(names)
        XCTAssertEqual(rows.map(\.id), ["a", "b", "d"])
        XCTAssertThrowsError(try names.unmerge("d")) { XCTAssertEqual($0 as? NameRefusal, .changed) }
    }

    /// A category change moves the whole group; a generated alias takes its
    /// last earlier one of that category, a custom one stays.
    func testSetCategoryMovesTheGroup() throws {
        let names = StandInNames.sample()
        try names.rename("d", to: "Dee")
        try names.setCategory("d", to: .organization)
        XCTAssertEqual(try view(names, "b").category, .organization)
        XCTAssertEqual(try view(names, "b").alias, "ORG_2")
        XCTAssertEqual(try view(names, "d").alias, "Dee", "a custom alias stays")
        try names.setCategory("b", to: .person)
        XCTAssertEqual(try view(names, "b").alias, "PERSON_2", "its earlier alias of that category")
    }

    /// A rename gives a custom alias, whatever its shape, unless it takes
    /// back one of the name's generated aliases; a custom one stays through
    /// a category change, and its number never counts (Decision 87).
    func testARenamedAliasIsCustomUnlessTakenBack() throws {
        let names = StandInNames.sample()
        try names.rename("a", to: "PERSON_7")
        try names.setCategory("a", to: .organization)
        XCTAssertEqual(try view(names, "a").alias, "PERSON_7", "custom, though of generated shape")
        try names.rename("b", to: "Bob")
        try names.rename("b", to: "PERSON_2")
        try names.setCategory("b", to: .organization)
        XCTAssertEqual(try view(names, "b").alias, "ORG_2", "taken back, so generated")
        XCTAssertEqual(try view(names, "d").alias, "ORG_3")
        try names.setCategory("b", to: .person)
        XCTAssertEqual(try view(names, "d").alias, "PERSON_3")
        XCTAssertEqual(StandInNames.number(of: "PERSON_999999999", in: .person), 999_999_999)
        XCTAssertNil(StandInNames.number(of: "PERSON_1000000000", in: .person), "nine digits at most")

        let other = StandInNames.sample()
        try other.rename("b", to: "PERSON_9223372036854775807")
        try other.setCategory("c", to: .person)
        XCTAssertEqual(try view(other, "c").alias, "PERSON_4", "a custom number counts for nothing")
    }

    /// A category round trip keeps a generated alias already of the
    /// category it comes to (Decision 87).
    func testACategoryRoundTripKeepsItsAlias() throws {
        let names = StandInNames.sample()
        try names.setCategory("a", to: .organization)
        XCTAssertEqual(try view(names, "a").alias, "ORG_2")
        try names.rename("a", to: "PERSON_1")
        try names.setCategory("a", to: .person)
        XCTAssertEqual(try view(names, "a").alias, "PERSON_1")
        XCTAssertEqual(try view(names, "a").category, .person)
    }

    /// Past the last generated alias of a category, a category change is
    /// refused, and no name of the group changes.
    func testNoAliasPastTheLastNumber() throws {
        func name(_ id: String, _ alias: String, _ category: mdoc.Category, earlier: [String] = [], into: String? = nil) -> StandInNames.Name {
            StandInNames.Name(
                view: NameView(id: id, alias: alias, category: category, wordings: [id], mergedInto: into), earlier: earlier)
        }
        let names = StandInNames([
            name("a", "PERSON_999999999", .person),
            name("b", "ORG_1", .organization, earlier: ["PERSON_5"]),
            name("c", "ORG_2", .organization, into: "b"),
        ], used: [])
        let before = names.names()
        XCTAssertThrowsError(try names.setCategory("b", to: .person)) {
            XCTAssertEqual($0 as? NameRefusal, .noAlias(.person))
        }
        XCTAssertEqual(names.names(), before, "b took back PERSON_5, then c found none left")

        // PERSON_0 is a generated alias, as the core reads one, so it comes back.
        let zero = StandInNames([name("a", "PERSON_999999999", .person), name("b", "ORG_1", .organization)], used: [])
        try zero.rename("b", to: "PERSON_0")
        try zero.rename("b", to: "ORG_1")
        try zero.setCategory("b", to: .person)
        XCTAssertEqual(try view(zero, "b").alias, "PERSON_0")
        XCTAssertNil(StandInNames.number(of: "PERSON_+5", in: .person), "digits only")
    }

    /// Forget erases the wordings of the name and of each name merged into
    /// it; its row leaves the list, and the forgotten name refuses actions.
    func testForgetErasesTheGroupsWordings() throws {
        let names = StandInNames.sample()
        try names.forget("b")
        XCTAssertEqual(rows(names).map(\.id), ["a", "c"])
        XCTAssertEqual(try view(names, "d").wordings, [])
        XCTAssertEqual(try view(names, "b").alias, "PERSON_2", "ids and aliases stay")
        XCTAssertThrowsError(try names.rename("b", to: "Bob")) { XCTAssertEqual($0 as? NameRefusal, .changed) }
        XCTAssertThrowsError(try names.rename("a", to: "PERSON_2")) {
            XCTAssertEqual($0 as? NameRefusal, .aliasHeld(alias: "PERSON_2", by: "b"))
        }
    }

    /// The list's actions go through `LibraryModel`, which reads the names
    /// again and hands back the refusal.
    func testTheListsActionsReturnTheirRefusal() throws {
        let seeded = try Fixture.seeded()
        let library = Fixture.app(seeded).library
        library.standInNames[seeded.harbour] = StandInNames.sample()
        XCTAssertTrue(library.names(of: seeded.harbour).canChange)
        XCTAssertEqual(library.changeNames(of: seeded.harbour) { try $0.rename("a", to: "PERSON_2") },
                       .aliasHeld(alias: "PERSON_2", by: "b"))
        XCTAssertEqual(library.changeNames(of: seeded.harbour) { try $0.merge("c", into: "a") }, .otherCategory(.person))
        XCTAssertNil(library.changeNames(of: seeded.harbour) { try $0.setCategory("c", to: .person) })
        XCTAssertNil(library.changeNames(of: seeded.harbour) { try $0.merge("c", into: "a") })
        XCTAssertEqual(library.nameRows(of: seeded.harbour).map(\.id), ["a", "b"])
        XCTAssertFalse(library.names(of: seeded.ellison).canChange, "only that Project's names stand in")
    }
}
