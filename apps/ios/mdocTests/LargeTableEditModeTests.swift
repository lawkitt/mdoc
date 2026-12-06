import UIKit
import XCTest
@testable import mdoc

/// Edit mode in a document with a large table (ADR 0114, slice A), on the
/// real core: the pencil leaves the grids' cells alone inside SwiftUI's
/// update, ends a cell's selection on the way in, touches the cells only
/// when the mode changes, and keeps the line at the top of the view.
@MainActor
final class LargeTableEditModeTests: XCTestCase, TextViewHarnessTests {
    /// A two-column contract table long enough to scroll through, between
    /// paragraphs, as the rc.9 contract (invented text).
    static func text(rows: Int = 40, paragraphs: Int = 30) -> String {
        var lines = ["# Contract", "", "| Clause | Terms |", "|---|---|"]
        for row in 1...rows {
            lines.append(
                "| \(row).1. The seller delivers the goods named in annex \(row) within ten days. "
                    + "| \(row).2. The buyer pays for them within thirty days of delivery, by bank transfer. |")
        }
        lines.append("")
        for paragraph in 1...paragraphs {
            lines.append("Paragraph \(paragraph). Either party may end this contract by written notice.")
            lines.append("")
        }
        return lines.joined(separator: "\n")
    }

    /// The document shown in review, Show Markdown off.
    private func harness() throws -> Harness {
        let harness = try textViewHarness(
            text: Self.text(), title: "Contract", projectName: "Contract", rendered: true, editing: false)
        XCTAssertFalse(harness.view.isEditMode)
        return harness
    }

    /// What SwiftUI does when the model changes, inside its update.
    private func update(_ harness: Harness) {
        show(harness, inViewUpdate: true)
    }

    /// Lets what waits for the end of SwiftUI's update run.
    private func settle() {
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    }

    private func grid(_ harness: Harness) throws -> MarkdownTableView {
        try XCTUnwrap(harness.view.tableViews.first)
    }

    /// The pencil at row 17 of the rc.9 contract's table showed the end of
    /// the document. The text view was the first responder (a tap on the
    /// text, or a cell's selection ending hands it the focus), its caret
    /// where UIKit leaves it in review, at the text's end, and a first
    /// responder made editable scrolls to its caret. The line at the top of
    /// the view stays there (ADR 0110).
    func testThePencilInATableKeepsThePlace() throws {
        let harness = try harness()
        let view = harness.view
        let table = try grid(harness)
        let row = table.cells[17][0]
        view.setContentOffset(
            CGPoint(x: 0, y: table.frame.minY + row.frame.minY - view.adjustedContentInset.top), animated: false)
        view.layoutIfNeeded()
        let before = view.contentOffset.y
        XCTAssertGreaterThan(before, 1000)
        XCTAssertTrue(view.becomeFirstResponder())
        view.selectedRange = NSRange(location: view.textStorage.length, length: 0)
        harness.model.enterEditMode()
        update(harness)
        settle()
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        XCTAssertTrue(view.isEditMode)
        XCTAssertEqual(view.contentOffset.y, before, accuracy: 2, "the pencil moved the text")
        XCTAssertFalse(view.isFirstResponder, "no selection: the keyboard waits for a tap")
    }

    /// The same from a word selected in a cell, as on the phone.
    func testThePencilAfterASelectionInACellKeepsThePlace() throws {
        let harness = try harness()
        let view = harness.view
        let table = try grid(harness)
        let cell = table.cells[17][0]
        view.setContentOffset(
            CGPoint(x: 0, y: table.frame.minY + cell.frame.minY - view.adjustedContentInset.top), animated: false)
        view.layoutIfNeeded()
        let before = view.contentOffset.y
        view.selectedRange = NSRange(location: view.textStorage.length, length: 0)
        XCTAssertTrue(cell.becomeFirstResponder())
        cell.selectedRange = (cell.textStorage.string as NSString).range(of: "goods")
        harness.model.enterEditMode()
        update(harness)
        settle()
        RunLoop.main.run(until: Date().addingTimeInterval(0.5))
        XCTAssertTrue(view.isEditMode)
        XCTAssertEqual(view.contentOffset.y, before, accuracy: 2, "the pencil moved the text")
        XCTAssertEqual(harness.string.substring(with: view.selectedRange), "goods")
        view.resignFirstResponder()
    }

    /// Every update ran through every cell of every table (280 in the
    /// rc.9 contract's table), in review and in edit mode: an update that
    /// does not change the mode leaves the cells alone.
    func testAnUpdateThatKeepsTheModeLeavesTheCellsAlone() throws {
        let harness = try harness()
        let cell = try grid(harness).cells[5][1]
        // A mark no update makes: any write of the cells shows.
        cell.isUserInteractionEnabled = false
        update(harness)
        settle()
        XCTAssertFalse(cell.isUserInteractionEnabled, "a review update switched the cells")
        cell.isUserInteractionEnabled = true

        harness.model.enterEditMode()
        update(harness)
        settle()
        XCTAssertFalse(cell.isUserInteractionEnabled)
        cell.isUserInteractionEnabled = true
        update(harness)
        settle()
        XCTAssertTrue(cell.isUserInteractionEnabled, "an edit-mode update switched the cells")
    }
}
