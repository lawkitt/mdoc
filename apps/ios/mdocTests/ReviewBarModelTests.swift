import MdocFFI
import XCTest
@testable import mdoc

/// The review bar's model (ADR 0098): each document's own undo history,
/// over the real core and the seeded letters.
@MainActor
final class ReviewBarModelTests: XCTestCase {
    private func model() throws -> DocumentViewModel {
        let seeded = try Fixture.seeded()
        return try seeded.model(seeded.letter)
    }

    /// Each document has its own undo history (ADR 0104, #672): after a
    /// change in one document, the window's undo in another never reaches
    /// it, and back in the first its step undoes again.
    func testSwitchingDocumentsNeverUndoesTheOthersStep() throws {
        let seeded = try Fixture.seeded()
        let jobs = LongJobRunner(background: NoBackgroundContinuation())
        let letter = try seeded.model(seeded.letter, jobs: jobs)
        let other = try seeded.model(seeded.quotation, jobs: jobs)
        let window = UndoManager()
        window.groupsByEvent = false
        let letterScreen = UUID(), otherScreen = UUID()
        letter.attachSystemUndo(window, for: letterScreen)
        letter.beginReview()
        let first = try XCTUnwrap(letter.reviewedCandidate)
        func state() -> MentionState? { letter.snapshot.candidates.first { $0.original == first.original }?.state }
        window.beginUndoGrouping()
        letter.decideCurrent(.replace)
        window.endUndoGrouping()
        XCTAssertEqual(state(), .replaced)

        // The other document opens in the same window.
        letter.detachSystemUndo(for: letterScreen)
        other.attachSystemUndo(window, for: otherScreen)
        XCTAssertFalse(window.canUndo, "the window holds no step of the letter's")
        other.undoTapped()
        XCTAssertEqual(state(), .replaced, "the other document's Undo leaves the letter alone")

        // Back to the letter: ⌘Z reaches its step again.
        other.detachSystemUndo(for: otherScreen)
        letter.attachSystemUndo(window, for: UUID())
        XCTAssertTrue(window.canUndo)
        window.undo()
        XCTAssertEqual(state(), .proposed)
    }
}
