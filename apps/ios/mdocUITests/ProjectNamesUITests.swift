import XCTest

/// A Project page's names list on the stand-in names (#1599,
/// `MDOC_STAND_IN_NAMES=1`), until #1642 puts it on the Vault's table:
/// Unused, Merge from "Same name as …", Unmerge, Rename refused for an
/// alias another name holds, and Forget's question. The rules behind them
/// are ProjectNamesTests'.
final class ProjectNamesUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// The stand-in Project's Names.
    @MainActor
    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-mdoc-ui-testing"]
        app.launchEnvironment["MDOC_STAND_IN_NAMES"] = "1"
        app.launch()
        MdocUITest.revealSidebar(app)
        let project = app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'sidebar-project' AND label == %@", "Names check")).firstMatch
        XCTAssertTrue(project.waitUntilHittable(timeout: MdocUITest.timeout), "the stand-in Project")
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

    @MainActor
    func testTheNamesListMergesUnmergesRefusesAHeldAliasAndAsksBeforeForgetting() {
        let app = launch()
        let lee = row(app, "PERSON_4")
        XCTAssertTrue(lee.waitForExistence(timeout: MdocUITest.timeout), "the unused duplicate")
        XCTAssertTrue(lee.descendants(matching: .any)["project-name-unused"].exists)
        XCTAssertFalse(row(app, "PERSON_1").descendants(matching: .any)["project-name-unused"].exists, "in use")
        XCTAssertTrue(lee.staticTexts["Same name as PERSON_1"].exists)

        // Merge: PERSON_4 joins PERSON_1's group and its row goes.
        lee.buttons["project-name-merge"].tap()
        let ann = row(app, "PERSON_1")
        XCTAssertTrue(ann.staticTexts["Merged: PERSON_4 · Ann Lee"].waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertFalse(row(app, "PERSON_4").exists)

        // Unmerge: it comes back, unused again.
        ann.buttons["project-name-unmerge"].tap()
        XCTAssertTrue(row(app, "PERSON_4").waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(row(app, "PERSON_4").descendants(matching: .any)["project-name-unused"].exists)

        // Rename to PERSON_2, Mia Fox's alias: refused, nothing changes.
        menu(app, "PERSON_4", "Rename…")
        let field = app.alerts.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: MdocUITest.timeout))
        field.typeText(String(repeating: XCUIKeyboardKey.delete.rawValue, count: 8) + "PERSON_2")
        app.alerts.buttons["Save"].tap()
        let refusal = row(app, "PERSON_4").staticTexts["project-name-refusal"]
        XCTAssertTrue(refusal.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertEqual(refusal.label, "PERSON_2 is another name's alias, given to it or used before. Choose another alias.")

        // Forget asks first, then the row goes.
        menu(app, "PERSON_4", "Forget identity…")
        let forget = app.buttons["Forget Identity"].firstMatch
        XCTAssertTrue(forget.waitForExistence(timeout: MdocUITest.timeout), "Forget's question")
        XCTAssertTrue(app.staticTexts["Forget identity “PERSON_4”?"].exists)
        forget.tap()
        XCTAssertTrue(row(app, "PERSON_4").waitForNonExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(row(app, "PERSON_1").exists)
    }
}
