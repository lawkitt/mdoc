import MdocFFI
import UIKit
import XCTest
@testable import mdoc

/// Table editing in live preview (ADR 0109, slice 5), on the real core:
/// typing, ⌫ and paste in a cell change only that cell's bytes; a
/// selection deleted or replaced across a table, or inside a cell, keeps
/// the grids and the core's text the view's.
@MainActor
final class TableEditingTests: XCTestCase, TextViewHarnessTests {
    static let text = """
        # Rent

        | Item | Amount |
        | --- | ---: |
        | Rent | £1,150 |
        | Deposit | £1,725 |

        After the table.
        """

    func harness(text: String = text, rendered: Bool = true) throws -> Harness {
        let harness = try textViewHarness(text: text, title: "Rent", projectName: "Rent", rendered: rendered, editing: true)
        XCTAssertTrue(harness.view.isEditMode)
        return harness
    }

    var grid: (Harness) throws -> MarkdownTableView = { harness in
        try XCTUnwrap(harness.view.tableViews.first)
    }

    func tap(_ harness: Harness, row: Int, column: Int) throws {
        let table = try grid(harness)
        let cell = table.cells[row][column]
        harness.view.onTableTap?(table, CGPoint(x: cell.frame.maxX - 2, y: cell.frame.midY))
        harness.coordinator.textViewDidChangeSelection(harness.view)
        harness.coordinator.refreshToolbar(harness.view)
    }

    /// The text outside `span` (UTF-16, in `before`) is the same in `after`.
    func assertOnlyInside(_ span: NSRange, _ before: String, _ after: String, file: StaticString = #filePath, line: UInt = #line) {
        let old = before as NSString, new = after as NSString
        let grown = new.length - old.length
        XCTAssertEqual(new.substring(to: span.location), old.substring(to: span.location), "before the cell", file: file, line: line)
        XCTAssertEqual(
            new.substring(from: NSMaxRange(span) + grown), old.substring(from: NSMaxRange(span)), "after the cell",
            file: file, line: line)
    }

    /// A selection from the text above into a cell, deleted: the text
    /// restyles whole, its grids as the core reads the tables.
    func testADeleteAcrossATablesEdgeRestylesTheWholeText() throws {
        let harness = try harness()
        let start = harness.string.range(of: "Rent\n").location
        let end = harness.string.range(of: "| Item").location + 3
        let range = NSRange(location: start, length: end - start)
        harness.view.selectedRange = range
        change(harness, range, "")
        XCTAssertTrue(harness.shown.hasPrefix("# tem |"), harness.shown)
        XCTAssertEqual(coreText(harness), harness.shown)
        XCTAssertEqual(harness.view.tableViews.count, MarkdownStyling(markdown: harness.shown).tables.count)
    }

    /// A selection in a cell deleted: the core deletes it, so a backslash
    /// left before the cell's border is doubled and the border stays one.
    func testDeletingASelectionKeepsTheCellsBorder() throws {
        let harness = try harness(text: "| A | B |\n| - | - |\n| \\word| b |")
        let word = harness.string.range(of: "word")
        harness.view.selectedRange = word
        harness.coordinator.textViewDidChangeSelection(harness.view)
        XCTAssertEqual(harness.view.selectedRange, word, "a selection in one cell is kept")
        XCTAssertFalse(change(harness, word, ""))
        XCTAssertTrue(harness.shown.hasSuffix("| \\\\| b |"), harness.shown)
        XCTAssertEqual(MarkdownStyling(markdown: harness.shown).tables.first?.rows.map(\.cells.count), [2, 2])
        XCTAssertEqual(coreText(harness), harness.shown)
    }

    /// Text holding a whole table replaced (Select All, typing): the grid
    /// goes with it.
    func testReplacingTextHoldingATableTakesItsGrid() throws {
        let harness = try harness()
        let all = NSRange(location: 0, length: harness.string.length)
        harness.view.selectedRange = all
        change(harness, all, "x")
        XCTAssertEqual(harness.shown, "x")
        XCTAssertTrue(harness.view.tableViews.isEmpty, "the old grid is gone")
        XCTAssertEqual(coreText(harness), harness.shown)
    }

    /// Random typing, deletes, pastes and moves in random cells: after each
    /// step only the bytes between that cell's pipes changed, every row
    /// keeps its cells, and the core's text is the view's string.
    func testCellTypingFuzzChangesOnlyThatCell() throws {
        let harness = try harness()
        var random = SeededRandom(seed: 0x7461626c)
        let pieces = ["a", " ", "|", "\\", "\\|", "я", "😀", "**b**", "x\ny", "`"]
        for step in 1...200 {
            let table = try grid(harness)
            let row = random.next(below: table.cells.count)
            let column = random.next(below: table.cells[row].count)
            try tap(harness, row: row, column: column)
            for _ in 0..<random.next(below: 4) { harness.toolbar.run(.moveInTable(.left)) }
            guard let hit = harness.view.caretCell else { continue }
            let span = try XCTUnwrap(hit.table.span(of: hit.view))
            let before = harness.shown
            let counts = MarkdownStyling(markdown: before).tables.first?.rows.map(\.cells.count)
            let op = random.next(below: 8)
            switch op {
            case 0...3:
                let piece = pieces[random.next(below: pieces.count)]
                if piece.contains("\n") || piece.count > 1 {
                    change(harness, harness.view.selectedRange, piece)
                } else {
                    type(harness, piece)
                }
            case 4, 5:
                if harness.view.selectedRange.location > 0 { backspace(harness) }
            case 6:
                UIPasteboard.general.string = pieces[random.next(below: pieces.count)]
                harness.view.paste(nil)
            default:
                harness.toolbar.run(.moveInTable([.left, .right][random.next(below: 2)]))
            }
            assertOnlyInside(span, before, harness.shown)
            XCTAssertEqual(
                MarkdownStyling(markdown: harness.shown).tables.first?.rows.map(\.cells.count), counts,
                "step \(step) op \(op): \(harness.shown.debugDescription)")
            if coreText(harness) != harness.shown {
                XCTFail("step \(step) op \(op): core \(coreText(harness).debugDescription) view \(harness.shown.debugDescription)")
                return
            }
        }
    }
}
