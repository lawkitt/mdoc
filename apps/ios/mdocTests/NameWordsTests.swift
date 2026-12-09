import MdocFFI
import XCTest
@testable import mdoc

/// Fix the words on a found name (ADR 0114), through the real core: a
/// replaced name stays replaced, and edit mode never edits the draft that
/// shows its original.
@MainActor
final class NameWordsTests: XCTestCase {
    private func model() throws -> DocumentViewModel {
        let seeded = try Fixture.seeded()
        return try seeded.model(seeded.letter)
    }

    /// The UTF-8 range of the `nth` `words` in `text`.
    private func range(of words: String, in text: String, nth: Int = 0) throws -> SourceRange {
        var from = text.startIndex
        var found: Range<String.Index>?
        for _ in 0...nth {
            found = try XCTUnwrap(text.range(of: words, range: from..<text.endIndex))
            from = found!.upperBound
        }
        let match = try XCTUnwrap(found)
        let start = text.utf8.distance(from: text.startIndex, to: match.lowerBound)
        return SourceRange(start: start, end: start + words.utf8.count)
    }

    // MARK: Fix the words

    /// A replaced name shows its original while its words are fixed, and
    /// stays replaced under its alias after.
    func testAReplacedNameShowsItsOriginalWhileFixed() throws {
        let model = try model()
        let tom = try XCTUnwrap(model.snapshot.candidates.first { $0.original == "Priya Nandakumar" })
        model.decide(tom.id, .replace, scope: .all)
        let replaced = try XCTUnwrap(model.snapshot.candidates.first { $0.original == "Priya Nandakumar" })
        XCTAssertEqual(replaced.state, .replaced)
        model.beginFixWords(replaced.id)
        let fix = try XCTUnwrap(model.wordsFix)
        XCTAssertTrue(model.shownSnapshot.markdown.contains("colleague Priya Nandakumar on"))
        XCTAssertFalse(model.snapshot.markdown.contains("colleague Priya Nandakumar on"))
        XCTAssertEqual(model.shownSnapshot.candidate(replaced.id)?.state, .proposed)
        // Wider: "colleague Priya Nandakumar".
        let wider = try range(of: "colleague Priya Nandakumar", in: fix.draft.snapshot.markdown)
        XCTAssertLessThanOrEqual(fix.draft.bounds.start, wider.start)
        model.fixSelectionChanged(wider)
        model.confirmFixWords()
        XCTAssertTrue(model.snapshot.markdown.contains("your \(replaced.alias) on"))
        XCTAssertFalse(model.snapshot.markdown.contains("colleague"), "the new words are replaced")
        XCTAssertNil(model.wordsFix)
    }

    /// Edit mode ends Fix the words: the text edited is the core's, not a
    /// replaced name's draft.
    func testEditModeEndsFixTheWords() throws {
        let model = try model()
        let name = try XCTUnwrap(model.snapshot.candidates.first { $0.original == "Priya Nandakumar" })
        model.decide(name.id, .replace, scope: .all)
        let replaced = try XCTUnwrap(model.snapshot.candidates.first { $0.original == "Priya Nandakumar" })
        model.beginFixWords(replaced.id)
        XCTAssertNotEqual(model.shownSnapshot.markdown, model.snapshot.markdown)
        model.enterEditMode()
        XCTAssertNil(model.wordsFix)
        XCTAssertEqual(model.shownSnapshot.markdown, model.snapshot.markdown)
    }
}
