import UIKit
import XCTest
@testable import mdoc

/// Copy for AI and Share refusals (#1209 decisions 13 and 14): a known
/// name written out is refused, Replace N and copy hands out the text
/// replaced, and Review proposes a name another document added since.
@MainActor
final class HandOffRefusalTests: XCTestCase {
    /// The core's words for its refusals, which never show.
    private static let coreWords = ["not ready for AI", "NamesNotReplaced", "ChangedSinceReview", "NotReviewed", "Vault"]

    private func assertPlain(_ text: String, file: StaticString = #filePath, line: UInt = #line) {
        for word in Self.coreWords {
            XCTAssertFalse(text.contains(word), "\(text) holds the core's \(word)", file: file, line: line)
        }
    }

    /// The letter with Maya Ellison kept as written and every other name
    /// replaced: the review is done, but the quotation replaced her in the
    /// same Project, so the Vault refuses one known name written out. The
    /// phone offers no Keep in a Project (#1914): the Keep is the core's,
    /// as one made before that or on the desktop.
    private func keptKnownName() throws -> (DocumentViewModel, Seeded) {
        let seeded = try Fixture.seeded()
        let model = try seeded.model(seeded.letter)
        let maya = try XCTUnwrap(model.snapshot.identities.first { $0.primaryWording == "Maya Ellison" })
        let first = try XCTUnwrap(model.snapshot.mentions(of: maya.id).first)
        XCTAssertTrue(model.perform { try model.session.decide(first.id, .keep, scope: .all) })
        model.replaceAllPending()
        XCTAssertEqual(model.snapshot.phase, .ready)
        try model.session.saveChanges()
        return (model, seeded)
    }

    /// Each cause a copy is refused for has its own words, these, as on the
    /// desktop (`a_refusals_words_say_its_cause`): the Vault's causes, then
    /// the open review's. A known name written out where the review shows
    /// nothing of it has no cause of its own here: `namesNotReplaced` is
    /// both, and Review resolves both.
    func testEachCauseOfARefusalHasItsOwnWords() {
        let saved: [(SavedReadiness, String)] = [
            (.notReviewed, "The new text isn't checked yet"),
            (.changedSinceReview, "Changed since its review"),
            (.namesNotReplaced(1), "1 known name is written out"),
            (.partlyHidden(wording: "Anna Petrova", alias: "PERSON_1"), "A known name is only partly hidden"),
            (.aliasIsAName(alias: "PERSON_1"), "An alias is also a known name"),
            (.excludedFromAI, "Excluded from AI"),
        ]
        let open: [(HandOffRefusal, String)] = [
            (.namesToDecide(names: 2, proposals: 3), "2 names left to decide"),
            (.notScanned, "Names not looked for yet"),
            (.notRead, "The document isn't ready yet"),
            (.namesNotChecked, "Check the names yourself"),
        ]
        for (cause, words) in saved {
            XCTAssertEqual(HandOffRefusal(cause)?.reason, words)
        }
        for (cause, words) in open {
            XCTAssertEqual(cause.reason, words)
        }
        let refusals = saved.compactMap { HandOffRefusal($0.0) } + open.map(\.0)
        XCTAssertEqual(Set(refusals.map(\.reason)).count, saved.count + open.count)
        XCTAssertEqual(Set(refusals.map(\.detail)).count, saved.count + open.count)
    }

    /// A known name written out: the tap refuses in the app's words, and
    /// once saved the bar and the menu say so before any tap, with Review,
    /// which opens the bar on the kept name.
    func testAKnownNameWrittenOutIsRefusedWithReview() async throws {
        let (model, _) = try keptKnownName()

        XCTAssertThrowsError(try model.session.copyForAI()) { error in
            guard case CoreError.handOffRefused(.namesWrittenOut(let count)) = error else {
                return XCTFail("\(error)")
            }
            XCTAssertGreaterThan(count, 0)
            assertPlain(error.localizedDescription)
        }
        model.copyForAI { _ in XCTFail("copied") }
        let refusal = try XCTUnwrap(model.refusal)
        XCTAssertNil(model.errorMessage)
        assertPlain(refusal.reason)
        assertPlain(refusal.detail)

        await model.checkSaved().value
        XCTAssertEqual(model.handOffRefusal, refusal)
        XCTAssertEqual(model.handOffBlockedReason, refusal.reason)
        XCTAssertEqual(model.primaryAction, .handOff)
        XCTAssertEqual(model.step(for: refusal), .review)

        model.take(.review)
        XCTAssertNil(model.refusal)
        XCTAssertEqual(model.review.reviewedCandidate?.original, "Maya Ellison")
    }

    /// Not yet reviewed: N names left to decide, and Replace N and copy
    /// replaces them as one step and copies.
    func testReplaceAndCopyReplacesThenCopies() throws {
        let seeded = try Fixture.seeded()
        let model = try seeded.model(seeded.letter)
        let pending = model.snapshot.pendingCount
        let names = model.identityCounts.toReview
        XCTAssertGreaterThan(names, 1)
        let refusal = HandOffRefusal.namesToDecide(names: names, proposals: pending)
        XCTAssertEqual(model.handOffRefusal, refusal)
        XCTAssertEqual(model.handOffBlockedReason, "\(names) names left to decide")
        XCTAssertEqual(model.step(for: refusal), .replaceAndCopy(pending))
        XCTAssertEqual(HandOffRefusal.Step.replaceAndCopy(pending).title, "Replace \(pending) and copy")

        UIPasteboard.general.string = ""
        model.take(.replaceAndCopy(pending))

        XCTAssertEqual(model.snapshot.pendingCount, 0)
        XCTAssertNil(model.refusal)
        XCTAssertEqual(model.notice, "Copied for AI")
        let copied = try XCTUnwrap(UIPasteboard.general.string)
        XCTAssertFalse(copied.contains("Maya Ellison"))
        XCTAssertEqual(model.toast?.actionTitle, "Undo", "one undoable step")
    }

    /// A name right before a digit, where its alias would read as another's:
    /// Replace N and copy replaces the rest, says what to do with it, and
    /// copies nothing.
    func testANameBeforeADigitIsLeftAndNamed() throws {
        let (core, storage) = try Fixture.core()
        let letter = "Write to ann.baker@example.invalid about Elm *Row LLP*1 today."
        let session = try core.library.importDocument(.text(letter), title: "Letter", into: nil)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.scan(observer: TestObserver())
        let model = DocumentViewModel(
            session: session, jobs: LongJobRunner(background: NoBackgroundContinuation()), storage: storage)
        let text = model.snapshot.markdown
        let start = text[..<(try XCTUnwrap(text.range(of: "Elm *Row LLP*"))).lowerBound].utf8.count
        model.markSelection(SourceRange(start: start, end: start + "Elm *Row LLP*".utf8.count), as: .organization)
        XCTAssertEqual(model.snapshot.pendingCount, 2)

        UIPasteboard.general.string = ""
        model.take(.replaceAndCopy(2))

        XCTAssertTrue(model.snapshot.markdown.hasSuffix("EMAIL_1 about Elm *Row LLP*1 today."), model.snapshot.markdown)
        let why = "“Elm *Row LLP*” can't be replaced, because a letter or digit comes right after it. Put a space after it."
        XCTAssertEqual(model.toast?.text, why)
        XCTAssertEqual(model.toast?.actionTitle, "Undo", "the email was replaced")
        XCTAssertEqual(UIPasteboard.general.string, "")
        XCTAssertEqual(HandOffRefusal.changeInText(wording: "Elm *Row LLP*", cause: .runsOn).detail, why)

        // The rest replaced, another tap changes nothing and says so again.
        model.toast = nil
        model.replaceAllPending()
        XCTAssertEqual(model.toast?.text, why)
        XCTAssertNil(model.toast?.actionTitle)
    }

    /// A name another document of the Project replaced after this review
    /// began: the open review lacks it, so Review opens the document again
    /// from the Vault, which proposes it, and the bar opens on it.
    func testReviewProposesANameAnotherDocumentAddedSince() async throws {
        let (core, storage) = try Fixture.core()
        let ellison = try Fixture.createProject(Letters.ellisonProject, in: core)
        let note = try core.library.importDocument(.text("# Note\n\nCall Zara Quinn on Monday."), title: "Note", into: ellison)
        _ = try note.recognize(observer: TestObserver())
        let jobs = LongJobRunner(background: NoBackgroundContinuation())
        let model = DocumentViewModel(session: note, jobs: jobs, storage: storage, findsNames: false)
        try note.saveChanges()
        model.copyForAI { _ in }
        XCTAssertEqual(model.refusal, .namesNotChecked)
        XCTAssertTrue(model.confirmNamesChecked())
        await model.checkSaved().value
        XCTAssertNil(model.handOffRefusal, "nothing to replace, decided by hand and checked")

        let other = try core.library.importDocument(.text("Zara Quinn signed."), title: "Other", into: ellison)
        _ = try other.recognize(observer: TestObserver())
        _ = try other.propose([.init(wording: "Zara Quinn", category: .person)])
        _ = try other.replaceAllPending()
        try other.saveChanges()

        await model.checkSaved().value
        XCTAssertEqual(model.handOffRefusal, .namesWrittenOut(1))
        XCTAssertTrue(model.snapshot.candidates.isEmpty, "the open review lacks it")
        model.take(.review)
        XCTAssertEqual(model.snapshot.pendingCount, 1)
        XCTAssertEqual(model.review.reviewedCandidate?.original, "Zara Quinn")
    }

    /// A known address the text hides only in part, the review showing
    /// nothing: the refusal names it and Fix the words of the alias inside
    /// it, the one step that hides all of it (#1961).
    func testANameHiddenInPartNamesFixTheWords() async throws {
        let (core, storage) = try Fixture.core()
        let ellison = try Fixture.createProject(Letters.ellisonProject, in: core)
        let note = try core.library.importDocument(.text("Dee paid 12 Harbour Street, Leeds today."), title: "Note", into: ellison)
        _ = try note.recognize(observer: TestObserver())
        _ = try note.propose([.init(wording: "Leeds", category: .address)])
        _ = try note.replaceAllPending()
        try note.saveChanges()
        let jobs = LongJobRunner(background: NoBackgroundContinuation())
        let model = DocumentViewModel(session: note, jobs: jobs, storage: storage, findsNames: true)

        let other = try core.library.importDocument(.text("Dee met 12 Harbour Street, Leeds."), title: "Other", into: ellison)
        _ = try other.recognize(observer: TestObserver())
        _ = try other.propose([.init(wording: "12 Harbour Street, Leeds", category: .address)])
        _ = try other.replaceAllPending()
        try other.saveChanges()

        await model.checkSaved().value
        let refusal = try XCTUnwrap(model.handOffRefusal)
        XCTAssertEqual(refusal, .partlyHidden(wording: "12 Harbour Street, Leeds", alias: "ADDRESS_1"))
        XCTAssertEqual(refusal.detail, "“12 Harbour Street, Leeds” is only partly hidden. Fix the words of ADDRESS_1 to cover all of it.")
        assertPlain(refusal.reason)
    }

    /// #1914 (review of #2014, finding 10): in a Project no Keep is offered,
    /// by the card, K, the menus or Select, and Not a name takes its place;
    /// an Unfiled document still offers Keep.
    func testAProjectOffersNoKeep() throws {
        let seeded = try Fixture.seeded()
        let model = try seeded.model(seeded.letter)
        XCTAssertFalse(model.offersKeep)
        let maya = try XCTUnwrap(model.snapshot.identities.first { $0.primaryWording == "Maya Ellison" })
        let candidate = try XCTUnwrap(model.snapshot.candidates.first { $0.identityID == maya.id })
        XCTAssertEqual(candidate.state, .proposed)
        let card = model.cardActions(for: candidate)
        XCTAssertEqual([card.other, card.filled], [.notAName, .replace])
        XCTAssertNil(model.keyAction(.keep, for: candidate))
        XCTAssertFalse(model.actions(for: candidate).contains(.keep))
        XCTAssertEqual(model.actions(for: candidate).filter { $0 == .notAName }.count, 1)
        model.decide(identities: [maya.id], .keep)
        XCTAssertFalse(model.decide(identity: maya.id, .keep))
        let after = try XCTUnwrap(model.snapshot.candidates.first { $0.id == candidate.id })
        XCTAssertEqual(after.state, .proposed)
        // Replaced, nor the details list's pill nor Keep instead keeps it
        // (reader S on #2014).
        model.beginReview()
        model.select(candidate.id)
        model.decideMention(candidate.id, .replace)
        XCTAssertEqual(model.snapshot.candidates.first { $0.id == candidate.id }?.state, .replaced)
        model.select(candidate.id)
        model.decideMention(candidate.id, .keep)
        model.changeCurrent(.keep)
        XCTAssertEqual(model.snapshot.candidates.first { $0.id == candidate.id }?.state, .replaced)

        let session = try seeded.library.importDocument(.text(Letters.letter), title: "Unfiled", into: nil)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.propose(Letters.names)
        let unfiled = DocumentViewModel(
            session: session, jobs: LongJobRunner(background: NoBackgroundContinuation()), storage: seeded.storage)
        XCTAssertTrue(unfiled.offersKeep)
        let proposed = try XCTUnwrap(unfiled.snapshot.candidates.first { $0.state == .proposed })
        let offered = unfiled.cardActions(for: proposed)
        XCTAssertEqual([offered.other, offered.filled], [.keep, .replace])
        XCTAssertEqual(unfiled.keyAction(.keep, for: proposed), .keep)
    }
}
