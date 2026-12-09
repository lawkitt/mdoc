import UIKit
import XCTest
@testable import mdoc

/// Ask AI (#1164 decision 11): what it hands the share sheet, when it
/// refuses, and that the AI connector preview starts off.
@MainActor
final class AskAITests: XCTestCase {

    /// Ask AI on a Ready document whose title holds a client's name: the
    /// sheet gets the Vault's text with aliases, titled by the file's
    /// neutral name (#1205); neither carries an original.
    func testAskAISharesTheTextAndTitleWithNamesReplaced() throws {
        let (core, storage) = try Fixture.core()
        let ellison = try Fixture.createProject(Letters.ellisonProject, in: core)
        let session = try core.library.importDocument(.text(Letters.letter), title: "Maya Ellison letter", into: ellison)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.propose(Letters.names)
        let model = DocumentViewModel(
            session: session, jobs: LongJobRunner(background: NoBackgroundContinuation()), storage: storage)
        model.replaceAllPending()
        let maya = try XCTUnwrap(model.snapshot.candidates.first { $0.original == "Maya Ellison" })

        model.askAI()

        XCTAssertNil(model.errorMessage)
        XCTAssertNil(model.share, "Share's own sheet stays closed")
        let item = try XCTUnwrap(model.askAIShare?.items.first as? TitledText)
        XCTAssertEqual(model.askAIShare?.items.count, 1)
        XCTAssertTrue(item.text.contains(maya.alias))
        XCTAssertNeutralShareName(item.title)
        XCTAssertFalse(item.title.lowercased().contains("letter"), "nothing of the title")
        for original in Letters.names.map(\.wording) {
            XCTAssertFalse(item.text.contains(original), original)
            XCTAssertFalse(item.title.contains(original), original)
        }
        XCTAssertNil(item.file, "no file: Save to Files is left out")
        // What Copy for AI copies, byte for byte.
        var copied: String?
        model.copyForAI { copied = $0 }
        XCTAssertEqual(item.text, copied)
        XCTAssertEqual(model.replyOffer, .sharing)
    }

    /// Until the document is Ready, Ask AI refuses with why, opens no
    /// sheet and waits for no answer.
    func testAskAIIsRefusedUntilTheDocumentIsReady() throws {
        let seeded = try Fixture.seeded()
        let model = try seeded.model(seeded.letter)
        XCTAssertNotNil(model.handOffBlockedReason)

        model.askAI()

        XCTAssertNil(model.askAIShare)
        XCTAssertNotNil(model.refusal)
        XCTAssertNil(model.replyOffer)
        model.appLeft()
        model.appReturned()
        XCTAssertFalse(model.showsReplyBanner)
    }

    /// Settings › AI connector (preview) is off until turned on, and kept.
    func testThePreviewIsOffByDefault() {
        let preferences = Fixture.preferences()
        XCTAssertFalse(preferences.aiConnectorPreview)
        preferences.aiConnectorPreview = true
        XCTAssertTrue(preferences.aiConnectorPreview)
        preferences.reset()
        XCTAssertFalse(preferences.aiConnectorPreview)
    }
}
