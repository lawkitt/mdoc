import MdocFFI
import UIKit
import XCTest
@testable import mdoc

/// Edit mode's toolbar (ADR 0109, slice 4), on the real core: block
/// commands and formats keep the names candidates and the view's string
/// the core's.
@MainActor
final class EditToolbarTests: XCTestCase, TextViewHarnessTests {
    static let text = """
        # Lease

        The tenant pays **monthly** rent to [Riverside](https://example.com).

        - first
        - second

        ```
        code
        ```

        Last line.
        """

    /// `scanned`: the names are found and the first is replaced, so the
    /// text holds an alias and a proposed name.
    func harness(text: String = text, rendered: Bool = true, scanned: Bool = false) throws -> Harness {
        let harness = try textViewHarness(
            text: text, title: "Lease", projectName: "Lease", rendered: rendered, editing: true
        ) { session in
            if scanned, let first = try session.scan(observer: TestObserver()).candidates.first {
                _ = try session.decide(first.id, .replace, scope: .this)
            }
        }
        XCTAssertTrue(harness.view.isEditMode)
        return harness
    }

    func run(_ harness: Harness, _ command: EditCommand) {
        harness.toolbar.run(command)
    }

    /// Return in a numbered list writes the later numbers anew (#2274): the
    /// names in those items stay, replaced or not, and one Undo gives back
    /// the text.
    func testAListThatCountsAgainKeepsItsNames() throws {
        let text = """
            8. The fee
            9. Write to anna.smith@example.com
            10. Then to john.doe@example.org

            | Name | Files |
            | --- | --- |
            | Passport | 1 |
            """
        let harness = try harness(text: text, scanned: true)
        let before = harness.shown
        let names = harness.session.snapshot().candidates.map(\.original).sorted()
        XCTAssertEqual(names, ["anna.smith@example.com", "john.doe@example.org"])
        func check(_ what: String) {
            XCTAssertEqual(coreText(harness), harness.shown, what)
            let candidates = harness.session.snapshot().candidates
            XCTAssertEqual(candidates.map(\.original).sorted(), names, what)
            XCTAssertEqual(candidates.filter { $0.state == .replaced }.count, 1, what)
            let shown = harness.coordinator.livePreview.candidates
            XCTAssertEqual(shown.map(\.original).sorted(), names, "\(what): the view's")
            let map = UTF8Map(harness.shown)
            for candidate in candidates + shown {
                XCTAssertEqual(
                    harness.string.substring(with: map.range(of: candidate.range)),
                    candidate.state == .replaced ? candidate.alias : candidate.original, what)
            }
        }
        caret(harness, at: "The fee", offset: 7)
        type(harness, "\n")
        XCTAssertTrue(harness.shown.hasPrefix("8. The fee\n9. \n10. Write to "), harness.shown)
        XCTAssertTrue(harness.shown.contains("\n11. Then to "), harness.shown)
        check("after Return")
        run(harness, .indent)
        XCTAssertTrue(harness.shown.contains("\n9. Write to "), harness.shown)
        check("after Tab")
        run(harness, .outdent)
        XCTAssertTrue(harness.shown.contains("\n10. Write to "), harness.shown)
        check("after Shift+Tab")
        backspace(harness)
        check("after Backspace")
        harness.model.undo()
        show(harness)
        caret(harness, at: "\n10. Write to ")
        type(harness, "\n")
        XCTAssertTrue(harness.shown.contains("\n9. Write to "), harness.shown)
        XCTAssertTrue(harness.shown.contains("\n10. Then to "), harness.shown)
        check("after Return in the empty item")
        for _ in 0..<4 { harness.model.undo() }
        XCTAssertEqual(coreText(harness), before)
        // A selected item, deleted.
        show(harness)
        let item = harness.string.range(of: "8. The fee\n")
        select(harness, item)
        change(harness, item, "")
        XCTAssertTrue(harness.shown.hasPrefix("8. Write to "), harness.shown)
        XCTAssertTrue(harness.shown.contains("\n9. Then to "), harness.shown)
        check("after a deleted item")
        harness.model.undo()
        XCTAssertEqual(coreText(harness), before)
    }

    /// A list or task made of several paragraphs edits their line prefixes
    /// only, so the names in them stay candidates, in the core and in the
    /// view, and a table below stays on its own lines.
    func testListAndTaskKeepNamesAndTheTableBelow() throws {
        let text = """
            # Page 1

            Write to anna.smith@example.com about the lease.

            A

            Then to john.doe@example.org, long enough to wrap onto a second line of the screen.

            ## Details of the document

            | Name | Files |
            | --- | --- |
            | Passport | 1 |

            Last line.
            """
        let harness = try harness(text: text, scanned: true)
        let names = harness.session.snapshot().candidates.map(\.original).sorted()
        XCTAssertEqual(names, ["anna.smith@example.com", "john.doe@example.org"])
        XCTAssertEqual(harness.session.snapshot().candidates.filter { $0.state == .replaced }.count, 1)
        XCTAssertFalse(harness.shown.contains("anna.smith@example.com"), "an alias in the text")
        func check(_ what: String) throws {
            harness.view.layoutIfNeeded()
            XCTAssertEqual(harness.session.snapshot().candidates.map(\.original).sorted(), names, "\(what): the core's")
            let shown = harness.coordinator.livePreview.candidates
            XCTAssertEqual(shown.map(\.original).sorted(), names, "\(what): the view's")
            let map = UTF8Map(harness.shown)
            for candidate in shown {
                XCTAssertEqual(
                    harness.string.substring(with: map.range(of: candidate.range)),
                    candidate.state == .replaced ? candidate.alias : candidate.original, what)
            }
            XCTAssertEqual(coreText(harness), harness.shown, what)
            // The table stays a table, on its own lines.
            let grid = try XCTUnwrap(harness.view.tableViews.first, what)
            XCTAssertEqual(grid.table.anchor, harness.string.range(of: "| Name").location, "\(what): the grid's anchor")
        }
        func selectParagraphs() {
            let start = harness.string.range(of: "Write to").location
            let end = NSMaxRange(harness.string.range(of: "of the screen."))
            select(harness, NSRange(location: start, length: end - start))
        }
        // Checked as the command leaves the view, before anything shows the
        // core's snapshot again.
        func step(_ command: EditCommand) {
            run(harness, command)
        }
        try check("as opened")
        selectParagraphs()
        step(.task)
        XCTAssertTrue(harness.shown.contains(" about the lease.\n- [ ] A\n- [ ] Then to"), harness.shown)
        XCTAssertTrue(harness.shown.contains("- [ ] Write to "), harness.shown)
        try check("tasks")
        step(.list)
        XCTAssertTrue(harness.shown.contains(" about the lease.\n- A\n- Then to"), harness.shown)
        XCTAssertTrue(harness.shown.contains("- Write to "), harness.shown)
        try check("a list")
        step(.list)
        XCTAssertTrue(harness.shown.contains("lease.\n\nA\n\nThen to"), harness.shown)
        try check("paragraphs again")
        // One paragraph, the caret in it.
        caret(harness, at: "about the lease")
        step(.task)
        try check("one task")
        // The task button on a task checks its box: one character, and the
        // names on the line stay.
        step(.task)
        XCTAssertTrue(harness.shown.contains("- [x] Write to "), harness.shown)
        try check("checked")
        step(.task)
        XCTAssertTrue(harness.shown.contains("- [ ] Write to "), harness.shown)
        try check("unchecked")
        // Bold over the alias and the words after it, in the task: only
        // the markers are edited, on and off.
        func selectFromTheAlias() throws {
            let alias = try XCTUnwrap(harness.coordinator.livePreview.candidates.first { $0.state == .replaced })
            let start = UTF8Map(harness.shown).range(of: alias.range).location
            let end = NSMaxRange(harness.string.range(of: "about the lease"))
            select(harness, NSRange(location: start, length: end - start))
        }
        try selectFromTheAlias()
        step(.format(.bold))
        XCTAssertTrue(harness.shown.contains(" about the lease**."), harness.shown)
        try check("bold")
        try selectFromTheAlias()
        step(.format(.bold))
        XCTAssertFalse(harness.shown.contains("**"), harness.shown)
        try check("bold off")
        caret(harness, at: "about the lease")
        step(.turnInto(.heading2))
        try check("a heading")
    }
}
