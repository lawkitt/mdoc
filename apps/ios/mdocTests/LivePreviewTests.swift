import UIKit
import XCTest
@testable import mdoc

/// Live-preview editing (ADR 0109, slice 3), on the real core: the rendered
/// view is edited with its string staying the source, and saves write it.
@MainActor
final class LivePreviewTests: XCTestCase, TextViewHarnessTests {
    static let text = """
        # Lease

        The **tenant** pays [rent](https://example.com) monthly.

        - first item
        - [ ] a task

        > quoted words

        | A | B |
        | --- | --- |
        | 1 | 2 |

        ![](scan.png)

        ```
        code **literal**
        ```

        ---

        Last line.
        """

    func harness(text: String = text, rendered: Bool = true) throws -> Harness {
        let harness = try textViewHarness(text: text, title: "Lease", projectName: "Lease", rendered: rendered, editing: true)
        XCTAssertTrue(harness.view.isEditable)
        return harness
    }

    /// Random edits and caret moves in live preview: the core's text stays
    /// the view's string, and saves write exactly it (ADR 0109's acceptance).
    func testTypingFuzzInLivePreview() throws {
        let harness = try harness()
        var random = SeededRandom(seed: 0x6c697665)
        let pieces = ["a", " ", "\n", "**", "*", "#", "# ", "- ", "> ", "`", "```", "[x](y)", "é", "😀", "|", "---"]
        for step in 1...300 {
            let length = harness.string.length
            func boundary(_ value: Int) -> Int {
                guard value < length else { return length }
                return harness.string.rangeOfComposedCharacterSequence(at: value).location
            }
            let at = boundary(random.next(below: length + 1))
            caret(harness, at: at)
            let caret = harness.view.selectedRange.location
            let op = random.next(below: 10)
            switch op {
            case 0...4:
                type(harness, pieces[random.next(below: pieces.count)])
            case 5, 6:
                if caret > 0 { backspace(harness) }
            case 7:
                if caret < harness.string.length {
                    change(harness, harness.string.rangeOfComposedCharacterSequence(at: caret), "")
                }
            case 8:
                harness.model.undoTapped()
                show(harness)
            default:
                harness.model.redoTapped()
                show(harness)
            }
            let core = harness.session.snapshot()
            if core.markdown != harness.shown {
                XCTFail("step \(step) op \(op) at \(at) caret \(caret): core \(core.markdown.debugDescription) view \(harness.shown.debugDescription)")
                return
            }
            if harness.coordinator.content?.textRevision != core.textRevision {
                XCTFail("step \(step) op \(op) at \(at) caret \(caret): the shown revision lags the core's, \(core.markdown.debugDescription)")
                return
            }
            if step % 50 == 0 {
                try harness.session.saveChanges()
                let session = try XCTUnwrap(harness.session as? RealSession)
                let library = try XCTUnwrap(harness.library as? RealLibrary)
                let saved = try Fixture.savedText(try XCTUnwrap(session.vaultID), in: library)
                XCTAssertEqual(Data(saved.utf8), Data(harness.shown.utf8), "saved bytes at step \(step)")
            }
        }
    }
}
