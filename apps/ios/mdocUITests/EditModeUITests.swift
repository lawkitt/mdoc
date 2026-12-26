import XCTest

/// Edit mode with Show Markdown on (ADR 0109, slice 2): Edit, typing, ⌘Z
/// and ⇧⌘Z over the one undo line, Done, then a relaunch shows the text as
/// typed, saved by the core.
final class EditModeUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// Words no fixture has, typed at the caret.
    static let marker = "Zephyrine notes "

    @MainActor
    func testTypeUndoLeaveAndRelaunch() throws {
        let app = MdocUITest.launch()
        let document = MdocUITest.documentRow(app)
        XCTAssertTrue(document.waitForExistence(timeout: 60))
        document.tap()
        let text = app.textViews["document-text"]
        XCTAssertTrue(text.waitForExistence(timeout: 10))

        // Edit is offered with Show Markdown on, as in live preview.
        XCTAssertTrue(app.buttons["edit-button"].waitForExistence(timeout: MdocUITest.timeout))
        app.buttons["title-menu"].tap()
        let showMarkdown = MdocUITest.menuItem("Show Markdown", app)
        XCTAssertTrue(showMarkdown.waitForExistence(timeout: MdocUITest.timeout))
        showMarkdown.tap()
        let edit = app.buttons["edit-button"]
        XCTAssertTrue(edit.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertEqual(edit.label, "Edit text")
        edit.tap()

        // Done shows and the review bar stays away; with no selection the
        // keyboard waits for a tap in the text (ADR 0110). Once the screen
        // has settled, a keyboard on its way would have slid in.
        let done = app.buttons["done-editing"]
        XCTAssertTrue(done.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertEqual(done.label, "Done editing")
        XCTAssertFalse(app.descendants(matching: .any)["review-bar"].firstMatch.exists)
        MdocUITest.settledScreen()
        XCTAssertFalse(app.keyboards.firstMatch.exists, "the keyboard waits for a tap")
        MdocUITest.tapIntoText(app)

        app.typeText(Self.marker)
        XCTAssertTrue(text.wait(until: NSPredicate(format: "value CONTAINS %@", Self.marker), timeout: MdocUITest.timeout))

        // ⌘Z undoes the typing as one step; ⇧⌘Z makes it again.
        let undone = NSPredicate(format: "NOT (value CONTAINS %@)", "Zephyrine")
        XCTAssertTrue(press("z", .command, until: undone, in: text, app), "⌘Z undid the typing")
        let redone = NSPredicate(format: "value CONTAINS %@", Self.marker)
        XCTAssertTrue(press("z", [.command, .shift], until: redone, in: text, app), "⇧⌘Z made it again")

        // Done, then mdoc leaves the foreground: the typing is saved as the
        // scene leaves the active phase, before iOS lets it run in the
        // background (`MdocApp`), so it is stopped only once it is there
        // (#818).
        done.tap()
        XCTAssertTrue(edit.waitForExistence(timeout: MdocUITest.timeout))
        XCUIDevice.shared.press(.home)
        XCTAssertTrue(
            MdocUITest.wait(timeout: MdocUITest.timeout) {
                app.state == .runningBackground || app.state == .runningBackgroundSuspended
            }, "mdoc is in the background")
        app.terminate()

        // The same library, as the last launch left it. Below the detector's
        // floor what was typed waits to be read again, so the document isn't
        // among those to review.
        let again = XCUIApplication()
        again.launchArguments = ["-mdoc-ui-testing"]
        again.launchEnvironment["MDOC_KEEP_LIBRARY"] = "1"
        again.launch()
        MdocUITest.revealSidebar(again)
        again.buttons["sidebar-documents"].firstMatch.tap()
        let row = again.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'document-row' AND label BEGINSWITH %@", MdocUITest.title))
            .firstMatch
        XCTAssertTrue(row.waitForExistence(timeout: 30))
        row.tap()
        let reopened = again.textViews["document-text"]
        XCTAssertTrue(reopened.waitForExistence(timeout: 10))
        XCTAssertTrue(reopened.wait(until: NSPredicate(format: "value CONTAINS %@", "Zephyrine notes"), timeout: 10))
    }

    /// `key` with `flags` until `text` matches `done`. The first hardware
    /// key after the software keyboard can be lost in the switch (the caret
    /// stayed at the start in queue run 42740103288), so it goes again; with
    /// the typing the only step, a key past it changes nothing more (#818).
    @MainActor
    private func press(
        _ key: String, _ flags: XCUIElement.KeyModifierFlags, until done: NSPredicate, in text: XCUIElement,
        _ app: XCUIApplication
    ) -> Bool {
        for _ in 0..<4 {
            app.typeKey(key, modifierFlags: flags)
            if text.wait(until: done, timeout: 3) { return true }
        }
        return false
    }
}
