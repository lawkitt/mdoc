import UIKit
import XCTest

/// The Original on iPhone for a locked, partly scanned PDF: the import's
/// password comes first, even over the Original; once unlocked, Text waits
/// on the OCR model (the setup download) while the Original asks for its
/// own password and then shows the PDF.
final class OriginalChromeUITests: XCTestCase {
    override func setUpWithError() throws {
        continueAfterFailure = false
        try XCTSkipIf(UIDevice.current.userInterfaceIdiom == .pad, "an iPad shows the Original beside the text")
    }

    @MainActor
    func testALockedScanCanShowItsOriginalWhileImportNeedsTheOCRModel() throws {
        let app = MdocUITest.launch(seed: "tests/fixtures/pdf-source/partly-scanned-aes256.pdf")
        let row = MdocUITest.listedRow(
            app, NSPredicate(format: "identifier == 'document-row' AND label BEGINSWITH 'partly-scanned-aes256'"))
        XCTAssertTrue(row.waitForExistence(timeout: 60))
        row.tap()

        let importPassword = app.secureTextFields["document-password"]
        XCTAssertTrue(importPassword.waitForExistence(timeout: MdocUITest.timeout))
        let picker = app.segmentedControls["pane-picker"]
        picker.buttons["Original"].tap()
        XCTAssertTrue(importPassword.waitForExistence(timeout: MdocUITest.timeout))
        XCTAssertFalse(app.secureTextFields["original-password"].exists)
        importPassword.tap()
        importPassword.typeText("Petrov-2026")
        app.buttons["unlock-document"].tap()
        XCTAssertTrue(importPassword.waitForNonExistence(timeout: MdocUITest.timeout))

        picker.buttons["Text"].tap()
        XCTAssertTrue(app.buttons["setup-download"].waitForExistence(timeout: MdocUITest.timeout))
        picker.buttons["Original"].tap()
        let originalPassword = app.secureTextFields["original-password"]
        XCTAssertTrue(originalPassword.waitForExistence(timeout: MdocUITest.timeout))
        originalPassword.tap()
        originalPassword.typeText("Petrov-2026")
        app.buttons["unlock-original"].tap()
        XCTAssertTrue(app.descendants(matching: .any)["Original PDF"].firstMatch.waitForExistence(timeout: MdocUITest.timeout))
    }
}
