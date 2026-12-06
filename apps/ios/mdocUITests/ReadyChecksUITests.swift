import UIKit
import XCTest

/// A new name typed in edit mode is proposed before the document can be
/// shared, and the copy holds it replaced (#1209 item 44), in a running
/// build. The UI tests' seed is scanned with the structured rules, below
/// the floor. Nothing to replace being Ready, and an edit with no new name
/// staying Ready, are ReadyChecksTests'.
final class ReadyChecksUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// Copy on the bar, with the clipboard emptied first: Paste lights up
    /// once the text is on it, and no alert shows. (The "Copied for AI"
    /// notice can be gone by the time a tap returns.) Then Paste restores
    /// what was copied as a reply, which shows it holds `expected`, and
    /// `restored` values when names went out replaced.
    @MainActor
    private func copyForAI(
        _ app: XCUIApplication, holding expected: String, restored: Int,
        file: StaticString = #filePath, line: UInt = #line
    ) {
        UIPasteboard.general.items = []
        let copy = app.buttons["copy-for-ai"].firstMatch
        XCTAssertTrue(copy.waitForExistence(timeout: MdocUITest.timeout), "no Copy on the bar", file: file, line: line)
        copy.tap()
        let paste = app.descendants(matching: .any)["paste-reply"].firstMatch
        XCTAssertTrue(
            paste.wait(until: NSPredicate(format: "isEnabled == true"), timeout: MdocUITest.timeout), "nothing copied",
            file: file, line: line)
        XCTAssertFalse(app.alerts.firstMatch.exists, "an alert: \(app.alerts.firstMatch.label)", file: file, line: line)

        paste.tap()
        let reply = app.textViews["restored-text"]
        XCTAssertTrue(reply.waitForExistence(timeout: MdocUITest.timeout), "the copy did not paste", file: file, line: line)
        XCTAssertTrue(
            reply.wait(until: NSPredicate(format: "value CONTAINS %@", expected), timeout: MdocUITest.timeout),
            "the copy lacks “\(expected)”", file: file, line: line)
        let summary = app.staticTexts["restore-summary"]
        if restored > 0 {
            XCTAssertTrue(summary.label.contains("\(restored) value"), summary.label, file: file, line: line)
        }
    }

    /// Item 44: the agreement reviewed, then a new email typed in edit
    /// mode: at Done it is proposed, so Replace comes back before Share,
    /// and the copy holds it replaced: Paste restores two values.
    @MainActor
    func testANewNameTypedIsProposedAtDone() throws {
        let app = MdocUITest.launch()
        let row = MdocUITest.documentRow(app)
        XCTAssertTrue(row.waitForExistence(timeout: 60))
        row.tap()
        let primary = app.buttons["primary-action"]
        XCTAssertTrue(primary.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(primary.label.hasPrefix("Replace"), primary.label)
        primary.tap()
        XCTAssertTrue(primary.wait(until: NSPredicate(format: "label BEGINSWITH 'Share'"), timeout: MdocUITest.timeout))

        let edit = app.buttons["edit-button"]
        XCTAssertTrue(edit.waitForExistence(timeout: MdocUITest.timeout))
        edit.tap()
        let done = app.buttons["done-editing"]
        XCTAssertTrue(done.waitForExistence(timeout: MdocUITest.timeout))
        MdocUITest.tapIntoText(app)
        let sentence = " Copy bob.stone@example.com in."
        app.typeText(sentence)
        let text = app.textViews["document-text"]
        XCTAssertTrue(text.wait(until: NSPredicate(format: "value CONTAINS %@", sentence), timeout: MdocUITest.timeout))
        done.tap()

        XCTAssertTrue(edit.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(
            primary.wait(until: NSPredicate(format: "label BEGINSWITH 'Replace'"), timeout: MdocUITest.timeout),
            primary.label)
        primary.tap()
        XCTAssertTrue(primary.wait(until: NSPredicate(format: "label BEGINSWITH 'Share'"), timeout: MdocUITest.timeout))
        copyForAI(app, holding: "Copy bob.stone@example.com in.", restored: 2)
    }
}
