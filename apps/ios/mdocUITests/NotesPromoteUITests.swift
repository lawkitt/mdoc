import XCTest

/// Document notes (#1091 Decision 3) through the screens: Notes from the
/// document's menu keeps what was typed. Promote to Document and its way
/// back are DocumentNotesTests'.
final class NotesPromoteUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// The seeded agreement, open and with every name replaced.
    @MainActor
    private func openReviewed() -> XCUIApplication {
        let app = MdocUITest.launch()
        let document = MdocUITest.documentRow(app)
        XCTAssertTrue(document.waitForExistence(timeout: 60))
        document.tap()
        let primary = app.buttons["primary-action"]
        XCTAssertTrue(primary.waitForExistence(timeout: 30))
        if app.buttons["review-end"].exists { app.buttons["review-end"].tap() }
        if primary.label.hasPrefix("Replace") { primary.tap() }
        return app
    }

    @MainActor
    private func openNotes(_ app: XCUIApplication) -> XCUIElement {
        app.buttons["title-menu"].tap()
        let notes = MdocUITest.menuItem("Notes", app)
        XCTAssertTrue(notes.waitForExistence(timeout: MdocUITest.timeout))
        notes.tap()
        let editor = app.textViews["notes-editor"]
        XCTAssertTrue(editor.waitForExistence(timeout: MdocUITest.timeout))
        return editor
    }

    /// Notes typed and closed are there when Notes opens again, under the
    /// line that says they stay on the device.
    @MainActor
    func testNotesKeepWhatWasTyped() throws {
        let app = openReviewed()
        let editor = openNotes(app)
        XCTAssertTrue(app.descendants(matching: .any)["notes-hint"].firstMatch.exists)
        if !editor.wait(until: NSPredicate(format: "hasKeyboardFocus == true"), timeout: 5) { editor.tap() }
        editor.typeText("Ring the bank on Monday.")
        app.buttons["notes-done"].tap()
        XCTAssertTrue(editor.waitForNonExistence(timeout: MdocUITest.timeout))

        let again = openNotes(app)
        XCTAssertTrue(
            again.wait(until: NSPredicate(format: "value CONTAINS %@", "Ring the bank on Monday."), timeout: 10),
            "the notes, kept")
    }
}
