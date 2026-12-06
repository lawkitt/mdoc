import XCTest

/// A new document from the clipboard (ADR 0109, slice 6): the sidebar's +
/// menu's Paste opens it in Unfiled. New document, ⌘N, an untouched new
/// document leaving no row, its title and Find names again are
/// NewDocumentTests'.
final class NewDocumentUITests: XCTestCase {
    override func setUp() {
        continueAfterFailure = false
    }

    /// A fresh library.
    @MainActor
    private func launch() -> XCUIApplication {
        let app = XCUIApplication()
        app.launchArguments = ["-mdoc-ui-testing"]
        app.launch()
        return app
    }

    @MainActor
    private func row(_ app: XCUIApplication, title: String) -> XCUIElement {
        app.descendants(matching: .any)
            .matching(NSPredicate(format: "identifier == 'document-row' AND label BEGINSWITH %@", title))
            .firstMatch
    }

    /// One tap on the + menu's Paste opens the clipboard's text as a
    /// document titled by its first line, with no sheet and no paste
    /// prompt, in Unfiled: no import makes a Project of its own (#1091
    /// Decision 35).
    @MainActor
    func testOneTapPastesIntoUnfiled() throws {
        MdocUITest.copy("Lease for Ann Lee\n\nAnn Lee signed the lease.")
        let app = launch()
        MdocUITest.revealSidebar(app)
        app.buttons["new-menu"].firstMatch.tap()
        let paste = MdocUITest.menuItem("Paste", app)
        XCTAssertTrue(paste.waitForExistence(timeout: MdocUITest.timeout))
        paste.tap()
        XCTAssertTrue(app.textViews["document-text"].waitForExistence(timeout: MdocUITest.timeout), "no document after one tap")
        XCTAssertEqual(app.buttons["title-menu"].label, "Lease for Ann Lee")
        MdocUITest.revealSidebar(app)
        let unfiled = app.descendants(matching: .any)["sidebar-unfiled"].firstMatch
        XCTAssertTrue(unfiled.waitForExistence(timeout: MdocUITest.timeout))
        unfiled.tap()
        XCTAssertTrue(row(app, title: "Lease for Ann Lee").waitForExistence(timeout: MdocUITest.timeout), "listed in Unfiled")
    }
}
