import XCTest

/// A Project page's names list (#1642, `MDOC_SEED_NAMES=1`), with the
/// names `UITestSeed.reviewNames` makes:
/// Merge from "Same name as …" across categories after Change,
/// Unmerge, Rename refused for an alias another name holds and saved for
/// a free one, and Forget's question; the open letter follows them
/// (#1696). The rules behind them are ProjectNamesTests' and
/// FollowNamesTests'.
final class ProjectNamesUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// The names check Project's Names.
    @MainActor
    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-mdoc-ui-testing"]
        app.launchEnvironment["MDOC_SEED_NAMES"] = "1"
        app.launch()
        MdocUITest.revealSidebar(app)
        let project = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'sidebar-project' AND label == %@", "Names check")).firstMatch
        XCTAssertTrue(project.waitUntilHittable(timeout: MdocUITest.timeout), "the names check Project")
        project.tap()
        let segments = app.segmentedControls["project-segments"]
        XCTAssertTrue(segments.waitForExistence(timeout: MdocUITest.timeout), "the Project's page")
        segments.buttons["Names"].tap()
        return app
    }

    /// The row that shows as `alias`.
    @MainActor
    private func row(_ app: XCUIApplication, _ alias: String) -> XCUIElement {
        app.descendants(matching: .any).matching(identifier: "project-name-row")
            .containing(NSPredicate(format: "label == %@", alias)).firstMatch
    }

    /// A row's menu item, from a long press.
    @MainActor
    private func menu(_ app: XCUIApplication, _ alias: String, _ item: String) {
        let row = row(app, alias)
        XCTAssertTrue(row.waitUntilHittable(timeout: MdocUITest.timeout), alias)
        row.press(forDuration: 1)
        let button = app.buttons[item].firstMatch
        XCTAssertTrue(button.waitForExistence(timeout: MdocUITest.timeout), item)
        button.tap()
    }

    /// Rename's alert, `alias` typed over the alias in its field and
    /// saved. Save is tapped once the field holds the alias and Save takes
    /// taps, and the alert is gone after: on a phone, a tap the moment
    /// typing ends missed Save and left the alert up.
    @MainActor
    private func rename(_ app: XCUIApplication, to alias: String) {
        let field = app.alerts.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: MdocUITest.timeout))
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 8) + alias)
        XCTAssertTrue(field.wait(until: NSPredicate(format: "value == %@", alias), timeout: MdocUITest.timeout), "the field holds \(alias)")
        let save = app.alerts.buttons["Save"]
        XCTAssertTrue(save.waitUntilHittable(timeout: MdocUITest.timeout))
        save.tap()
        XCTAssertTrue(app.alerts.firstMatch.waitForNonExistence(timeout: 5), "the alert closes")
    }

    @MainActor
    func testTheNamesListMergesUnmergesRenamesAndAsksBeforeForgetting() {
        let app = launch()
        let duplicate = row(app, "ORG_2")
        XCTAssertTrue(duplicate.waitForExistence(timeout: MdocUITest.timeout), "the duplicate")
        // Unused waits for #1622: until then no saved document records the
        // names it refers to, and no row shows it.
        XCTAssertTrue(row(app, "PERSON_2").staticTexts["Merged: PERSON_3 · Dee"].exists)
        XCTAssertTrue(duplicate.staticTexts["Same name as PERSON_1 (Person)"].exists)

        // Merge across categories: refused, with the change it needs.
        duplicate.buttons["project-name-merge"].tap()
        let change = duplicate.buttons["project-name-change-category"]
        XCTAssertTrue(change.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertEqual(
            duplicate.staticTexts["project-name-refusal"].label,
            "That name's category is Person. Give this one the same category first, then merge.")
        change.tap()
        let moved = row(app, "PERSON_4")
        XCTAssertTrue(moved.staticTexts["Same name as PERSON_1"].waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertFalse(moved.staticTexts["project-name-refusal"].exists)

        // Merge: it joins PERSON_1's group and its row goes.
        moved.buttons["project-name-merge"].tap()
        let ann = row(app, "PERSON_1")
        XCTAssertTrue(ann.staticTexts["Merged: PERSON_4 · Ann Lee"].waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertFalse(row(app, "PERSON_4").exists)

        // Unmerge: it comes back.
        ann.buttons["project-name-unmerge"].tap()
        XCTAssertTrue(row(app, "PERSON_4").waitForExistence(timeout: MdocUITest.timeout))

        // Rename to PERSON_2, Bob Roe's alias: refused, nothing changes.
        menu(app, "PERSON_4", "Rename…")
        rename(app, to: "PERSON_2")
        let refusal = row(app, "PERSON_4").staticTexts["project-name-refusal"]
        XCTAssertTrue(refusal.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertEqual(refusal.label, "PERSON_2 is another name's alias, given to it or used before. Choose another alias.")

        // A free alias is saved.
        menu(app, "PERSON_4", "Rename…")
        rename(app, to: "CLIENT")
        XCTAssertTrue(row(app, "CLIENT").waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertFalse(row(app, "PERSON_4").exists)

        // Forget asks first, then the row goes.
        menu(app, "CLIENT", "Forget identity…")
        let forget = app.buttons["Forget Identity"].firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: MdocUITest.timeout), "Forget's question")
        XCTAssertTrue(app.staticTexts["Forget identity “CLIENT”?"].exists)
        forget.tap()
        XCTAssertTrue(row(app, "CLIENT").waitForNonExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(row(app, "PERSON_1").exists)

        // The letter, open since the seed reviewed it, followed each
        // action (#1696): the second Ann Lee shows CLIENT, its own alias
        // once forgotten, and its wording stays out.
        app.segmentedControls["project-segments"].buttons["Documents"].tap()
        let letter = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'document-row' AND label BEGINSWITH %@", "Names letter,"))
            .firstMatch
        XCTAssertTrue(letter.waitUntilHittable(timeout: MdocUITest.timeout), "the letter")
        letter.tap()
        let text = app.textViews["document-text"]
        XCTAssertTrue(text.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(text.wait(until: NSPredicate(format: "value CONTAINS %@", "Later CLIENT wrote"), timeout: MdocUITest.timeout))
    }
}
