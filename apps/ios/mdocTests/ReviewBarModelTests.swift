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

    /// A letter with "Daniel Bennett" beside Maya Bennett: whose the lone
    /// surname is waits for its own answer (#2043).
    private func doubtful() throws -> DocumentViewModel {
        let seeded = try Fixture.seeded()
        let session = try seeded.library.importDocument(
            .text("Maya Bennett signed. Ms Bennett agreed. Her husband, Daniel Bennett, objected."), title: "Note", into: nil)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.propose([.init(wording: "Maya Bennett", category: .person)])
        return try seeded.model(session.id)
    }

    /// Kept by the names list, Maya's mentions stay kept while the surname
    /// waits: her state mark then leads to it, and decides nothing.
    func testADoubtfulSurnameWaitsAfterKeepAll() throws {
        let model = try doubtful()
        model.decide(identities: [try XCTUnwrap(model.snapshot.identities.first).id], .keep)
        XCTAssertEqual(model.snapshot.candidates.map(\.state), [.kept, .kept, .proposed])
        model.toggle(try XCTUnwrap(model.snapshot.identities.first))
        XCTAssertEqual(model.snapshot.candidates.map(\.state), [.kept, .kept, .proposed])
        XCTAssertEqual(model.reviewing, model.snapshot.candidates.last?.id)
    }

    /// Replace all leaves the surname and its question; either answer takes
    /// the whole name, on its own, and only then may the text leave.
    func testAnAnswerTakesTheWholeNameInDoubt() throws {
        for same in [true, false] {
            let model = try doubtful()
            model.replaceAllPending()
            XCTAssertEqual(model.snapshot.markdown.contains("Daniel Bennett,"), true, model.snapshot.markdown)
            XCTAssertEqual(model.primaryAction, .review(1))
            model.openDoubt()
            model.setScope(.all)
            XCTAssertEqual(model.reviewScope, .this, "never with the others")
            let doubtful = try XCTUnwrap(model.reviewedCandidate)
            for key in [ReviewKey.return, .keep] {
                XCTAssertNil(model.keyAction(key, for: doubtful), "a key answers nothing")
            }
            model.returnKey()
            model.step(-1)
            model.step(1)
            XCTAssertEqual(model.reviewedCandidate, doubtful, "nor does a swipe")

            model.answerDoubt(same: same)
            let now = try XCTUnwrap(model.reviewedCandidate)
            XCTAssertEqual(now.original, "Daniel Bennett")
            model.decideCurrent(.replace)
            XCTAssertEqual(model.primaryAction, .handOff)
            let alias = try XCTUnwrap(model.snapshot.candidates.first).alias
            XCTAssertEqual(now.alias == alias, same)
            XCTAssertFalse(model.snapshot.markdown.contains("Daniel"))
        }
    }
}
