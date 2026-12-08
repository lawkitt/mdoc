import XCTest

/// Copy for AI and Share refusals in plain words (#1209): a known name
/// written out offers Review, and no refusal shows the core's words or
/// "Something went wrong". HandOffRefusalTests pin the other refusals
/// (not yet reviewed, changed since review, excluded from AI, below the
/// floor, not scanned) and their words.
final class HandOffRefusalUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    // MARK: Steps

    /// The seeded agreement, open, its one email proposed; in a Project
    /// whose other document replaced that email (`MDOC_SEED_KEEPER=1`).
    @MainActor
    private func openAgreement() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-mdoc-ui-testing"]
        app.launchEnvironment["MDOC_SEED_FILE"] = MdocUITest.repo.appendingPathComponent(MdocUITest.defaultSeed).path
        app.launchEnvironment["MDOC_SEED_KEEPER"] = "1"
        app.launch()
        let row = MdocUITest.documentRow(app)
        XCTAssertTrue(row.waitForExistence(timeout: 60))
        row.tap()
        XCTAssertTrue(app.textViews["document-text"].waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(app.buttons["primary-action"].waitForExistence(timeout: MdocUITest.timeout))
        return app
    }

    /// The email's review bar, from its underline.
    @MainActor
    private func reviewEmail(_ app: XCUIApplication) {
        let text = app.textViews["document-text"]
        let email = text.links[MdocUITest.email].firstMatch
        XCTAssertTrue(email.waitForExistence(timeout: 30))
        MdocUITest.tapAboveBottomBar(email, in: text, app)
    }

    /// The title menu, open on Copy for AI.
    @MainActor
    private func openMenu(_ app: XCUIApplication) {
        app.buttons["title-menu"].tap()
        XCTAssertTrue(MdocUITest.menuItem("Copy for AI", app).waitForExistence(timeout: MdocUITest.timeout))
    }

    /// Closes the open title menu with a tap beside it.
    @MainActor
    private func closeMenu(_ app: XCUIApplication) {
        MdocUITest.closeMenu(app)
        XCTAssertTrue(MdocUITest.menuItem("Copy for AI", app).waitForNonExistence(timeout: 5))
    }

    /// Copy for AI and Share in the open menu are off. Their reason is a
    /// menu item's subtitle, which XCUITest does not read:
    /// HandOffRefusalTests pin its words.
    @MainActor
    private func expectRefused(_ app: XCUIApplication, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertFalse(MdocUITest.menuItem("Copy for AI", app).isEnabled, "Copy for AI on", file: file, line: line)
        XCTAssertFalse(MdocUITest.menuItem("Share", app).isEnabled, "Share on", file: file, line: line)
    }

    /// Nothing on screen in the core's words, nor its catch-all alert.
    @MainActor
    private func expectNoCoreText(_ app: XCUIApplication, file: StaticString = #filePath, line: UInt = #line) {
        XCTAssertFalse(app.alerts["Something went wrong"].exists, "the catch-all alert", file: file, line: line)
        for words in ["not ready for AI", "NamesNotReplaced", "ChangedSinceReview", "NotReviewed", "excluded from AI."] {
            let found = app.descendants(matching: .any).matching(NSPredicate(format: "label CONTAINS %@", words))
            XCTAssertEqual(found.count, 0, "“\(words)” on screen", file: file, line: line)
        }
    }

    /// The bar's refusal note.
    @MainActor
    private func refusalNote(_ app: XCUIApplication) -> XCUIElement {
        app.descendants(matching: .any)["hand-off-refusal"].firstMatch
    }

    // MARK: Tests

    /// A known name written out: the email kept as written is a name its
    /// Project's other document replaces, so the review is done but the
    /// text may not leave (a lone keeper would be Ready: names-saved.md,
    /// "What a document may send written out"). The bar and the menu say
    /// so before any tap, and Review opens the bar on the email; replaced,
    /// Share comes back.
    @MainActor
    func testAKnownNameWrittenOutOffersReview() throws {
        let app = openAgreement()
        reviewEmail(app)
        let keep = app.buttons["review-keep"]
        XCTAssertTrue(keep.waitForExistence(timeout: MdocUITest.timeout))
        keep.tap()
        if app.buttons["review-end"].exists { app.buttons["review-end"].tap() }

        let note = refusalNote(app)
        XCTAssertTrue(note.waitForExistence(timeout: MdocUITest.timeout), "the bar offers Share")
        XCTAssertTrue(note.label.hasPrefix("1 known name is written out."), note.label)
        let primary = app.buttons["primary-action"]
        XCTAssertEqual(primary.label, "Review")
        XCTAssertFalse(app.buttons["copy-for-ai"].exists)
        openMenu(app)
        expectRefused(app)
        XCTAssertTrue(MdocUITest.menuItem("Review", app).exists)
        closeMenu(app)
        expectNoCoreText(app)

        primary.tap()
        let replace = app.buttons["review-replace"]
        XCTAssertTrue(replace.waitForExistence(timeout: MdocUITest.timeout), "Review opens no bar")
        replace.tap()
        if app.buttons["review-end"].exists { app.buttons["review-end"].tap() }
        XCTAssertTrue(note.waitForNonExistence(timeout: MdocUITest.timeout))
        XCTAssertTrue(primary.wait(until: NSPredicate(format: "label BEGINSWITH 'Share'"), timeout: MdocUITest.timeout))
    }
}
