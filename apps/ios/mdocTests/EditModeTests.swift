import SwiftUI
import UIKit
import XCTest
@testable import mdoc

/// Edit mode with Show Markdown on (ADR 0109, slice 2), on the real core:
/// the view's string stays the core's (and the saved file's), marked text
/// is committed, and the edit menu offers no way out of mdoc.
@MainActor
final class EditModeTests: XCTestCase, TextViewHarnessTests {
    private static let text = "# Agreement\n\nMaya Bennett signs first.\n\nThe tenant, Maya Bennett, pays rent.\n"

    private func harness(text: String = text) throws -> Harness {
        try textViewHarness(text: text, title: "Agreement", projectName: "Bennett", rendered: false, editing: false) {
            _ = try $0.propose([SampleDocument.Name(wording: "Maya Bennett", category: .person)])
        }
    }

    private func edit(_ harness: Harness) {
        harness.model.enterEditMode()
        XCTAssertTrue(harness.model.isEditing)
        show(harness)
        XCTAssertTrue(harness.view.isEditable)
    }

    // MARK: Marked text and offsets

    /// Done with text still marked commits it and sends it to the core
    /// before review reads the core's text.
    func testDoneCommitsMarkedText() throws {
        let harness = try harness()
        edit(harness)
        let view = harness.view
        XCTAssertTrue(view.becomeFirstResponder())
        view.selectedRange = NSRange(location: 0, length: 0)
        view.setMarkedText("日本", selectedRange: NSRange(location: 2, length: 0))
        try XCTSkipIf(view.markedTextRange == nil, "this host does not mark text")
        harness.coordinator.textViewDidChange(view)
        XCTAssertFalse(coreText(harness).contains("日本"), "marked text never reaches the core")
        harness.model.doneEditing()
        show(harness)
        XCTAssertTrue(coreText(harness).hasPrefix("日本"))
        XCTAssertEqual(harness.shown, coreText(harness))
    }

    /// After typing a multi-byte character, review maps selections with
    /// the typed text's offsets, not the ones from before the typing.
    func testReviewOffsetsFollowTypedText() async throws {
        let harness = try harness()
        edit(harness)
        type(harness, "😀", at: 0)
        await harness.model.discoverNow()
        show(harness)
        harness.model.doneEditing()
        show(harness)
        let shown = harness.shown as NSString
        let signs = shown.range(of: "signs")
        let source = harness.coordinator.offsets.sourceRange(signs)
        let bytes = Array(coreText(harness).utf8)
        XCTAssertEqual(String(decoding: bytes[source.start..<source.end], as: UTF8.self), "signs")
    }

    // MARK: The typing fuzz test (ADR 0109's acceptance)

    /// Random typing, deletes, pastes, unannounced changes, undo and redo:
    /// after each, the core's text is the view's, and each save writes
    /// exactly the view's string.
    func testTypingFuzzKeepsTheSavedBytesTheViewsString() throws {
        let harness = try harness()
        edit(harness)
        var random = SeededRandom(seed: 0x6d646f63)
        let pieces = ["a", "e", " ", "\n", "Maya", "é", "Ж", "😀", "👩‍⚖️", "**", "- ", "| x |", "PERSON_1"]
        for step in 1...400 {
            let text = harness.shown as NSString
            let length = text.length
            func boundary(_ value: Int) -> Int {
                guard value < length else { return length }
                return text.rangeOfComposedCharacterSequence(at: value).location
            }
            let start = boundary(random.next(below: length + 1))
            let end = boundary(min(length, start + random.next(below: 6)))
            switch random.next(below: 10) {
            case 0...4:
                type(harness, pieces[random.next(below: pieces.count)], at: start)
            case 5, 6:
                if end > start { change(harness, NSRange(location: start, length: end - start), "") }
            case 7:
                change(harness, NSRange(location: start, length: end - start), pieces.shuffled(using: &random).prefix(3).joined(),
                       announced: random.next(below: 2) == 0)
            case 8:
                harness.model.undoTapped()
                show(harness)
            default:
                harness.model.redoTapped()
                show(harness)
            }
            XCTAssertEqual(coreText(harness), harness.shown, "step \(step)")
            if step % 50 == 0 {
                try harness.session.saveChanges()
                let session = try XCTUnwrap(harness.session as? RealSession)
                let library = try XCTUnwrap(harness.library as? RealLibrary)
                let saved = try Fixture.savedText(try XCTUnwrap(session.vaultID), in: library)
                XCTAssertEqual(Data(saved.utf8), Data(harness.shown.utf8), "saved bytes at step \(step)")
            }
        }
    }

    // MARK: Clipboard and menu

    func testTheEditMenuHasCutCopyPasteAndSelectAllOnly() throws {
        let cut = UICommand(title: "Cut", action: #selector(UIResponderStandardEditActions.cut(_:)))
        let copy = UICommand(title: "Copy", action: #selector(UIResponderStandardEditActions.copy(_:)))
        let paste = UICommand(title: "Paste", action: #selector(UIResponderStandardEditActions.paste(_:)))
        let all = UICommand(title: "Select All", action: #selector(UIResponderStandardEditActions.selectAll(_:)))
        let lookUp = UICommand(title: "Look Up", action: NSSelectorFromString("_define:"))
        let share = UICommand(title: "Share…", action: NSSelectorFromString("_share:"))
        let bold = UICommand(title: "Bold", action: #selector(UIResponderStandardEditActions.toggleBoldface(_:)))
        let writing = UIAction(title: "Writing Tools") { _ in }
        let menu = CandidateTextView.editMenu(from: [
            UIMenu(options: .displayInline, children: [cut, copy, paste]), all, lookUp, share,
            UIMenu(title: "Format", children: [bold]), writing,
        ])
        func titles(_ element: UIMenuElement) -> [String] {
            if let menu = element as? UIMenu { return menu.children.flatMap(titles) }
            return [element.title]
        }
        XCTAssertEqual(titles(menu), ["Cut", "Copy", "Paste", "Select All"])

        let harness = try harness()
        edit(harness)
        harness.view.selectedRange = NSRange(location: 0, length: 3)
        XCTAssertTrue(harness.view.canPerformAction(#selector(UIResponderStandardEditActions.copy(_:)), withSender: nil))
        XCTAssertFalse(harness.view.canPerformAction(NSSelectorFromString("_define:"), withSender: nil))
    }
}

/// A small deterministic generator, so a failing fuzz run repeats.
struct SeededRandom: RandomNumberGenerator {
    private var state: UInt64

    init(seed: UInt64) { state = seed }

    mutating func next() -> UInt64 {
        state = state &* 6_364_136_223_846_793_005 &+ 1_442_695_040_888_963_407
        return state >> 33 ^ state
    }

    mutating func next(below bound: Int) -> Int {
        bound <= 1 ? 0 : Int(next() % UInt64(bound))
    }
}
