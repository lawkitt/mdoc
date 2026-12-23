import XCTest
@testable import mdoc

/// Pseudonymize text and Restore text as Shortcuts actions (#1164)
/// on the real core over the seeded Vault: Restore text uses only the
/// Project asked for or the one the user confirms, and nothing comes back while the preview
/// is off or a document is not Ready.
@MainActor
final class ShortcutActionsTests: XCTestCase {
    private let text = "Maya Ellison asked us to write to ann@example.com."

    /// The seeded library, with the alias the shared quotation gave Maya
    /// Ellison.
    private func seeded() throws -> (Seeded, String) {
        let seeded = try Fixture.seeded()
        let quotation = try seeded.session(seeded.quotation).snapshot()
        let alias = try XCTUnwrap(quotation.candidates.first { $0.original == "Maya Ellison" }?.alias)
        return (seeded, alias)
    }

    private func previewOn() -> Preferences {
        let preferences = Fixture.preferences()
        preferences.aiConnectorPreview = true
        return preferences
    }

    private func app(_ seeded: Seeded, preview: Bool = true) -> AppModel {
        let app = Fixture.app(seeded)
        app.preferences.aiConnectorPreview = preview
        return app
    }

    /// Every file under the Vault folder, to see that nothing is written.
    private func vaultFiles(_ seeded: Seeded) -> Set<String> {
        let items = FileManager.default.enumerator(at: seeded.storage.vault, includingPropertiesForKeys: nil)
        return Set((items?.allObjects as? [URL] ?? []).map(\.path))
    }

    // MARK: Restore text

    /// Restore text over `store`; `confirm` answers the question it asks,
    /// and the default fails the test, as nothing is to be asked.
    private func restore(
        _ reply: String, project: ProjectID? = nil, _ store: any ReplyStore, preferences: Preferences? = nil,
        confirm: (String) async throws -> Void = { XCTFail("asked: \($0)") }
    ) async throws -> String {
        try await ShortcutActions.restore(
            reply, project: project, store: store, preferences: preferences ?? previewOn(), confirm: confirm)
    }

    /// `restore` refuses with `failure`.
    private func assertRefused(
        _ failure: ShortcutFailure, file: StaticString = #filePath, line: UInt = #line,
        _ restore: () async throws -> String
    ) async {
        do {
            let text = try await restore()
            XCTFail("restored: \(text)", file: file, line: line)
        } catch {
            XCTAssertEqual(error as? ShortcutFailure, failure, "\(error)", file: file, line: line)
        }
    }

    /// Done-when: an alias the Project knows comes back as its original,
    /// with the Project its copy went to once confirmed, by name, and with
    /// it named unasked, and nothing is saved.
    func testRestoreTextReturnsTheOriginalsOfKnownAliases() async throws {
        let (seeded, alias) = try seeded()
        let before = vaultFiles(seeded)

        var questions: [String] = []
        let restored = try await restore("\(alias) agrees.", try seeded.replyStore()) { questions.append($0) }
        XCTAssertEqual(restored, "Maya Ellison agrees.")
        XCTAssertTrue(questions.last?.contains(Letters.ellisonProject) == true, "\(questions)")
        let named = try await restore("\(alias) agrees.", project: seeded.ellison, try seeded.replyStore())
        XCTAssertEqual(named, "Maya Ellison agrees.")
        XCTAssertEqual(vaultFiles(seeded), before, "Restore text saves nothing")
    }

    /// #2032: one Project left may be the wrong one. Cancelled, or with
    /// nobody there to answer, nothing restores.
    func testRestoreTextRestoresNothingUnlessTheGuessIsConfirmed() async throws {
        for lease in try [WrongGuess.leaseDeleted(), WrongGuess.plainWord()] {
            for refusal in [CancellationError(), CoreError.notFound] as [any Error] {
                await assertRefused(.notConfirmed) {
                    try await restore(lease.reply, try lease.store()) { _ in throw refusal }
                }
            }
        }
    }

    /// The Vault changed while the question was up: the Project asked about
    /// restores by its id, renamed or not, and one deleted is refused,
    /// never guessed again: the core restores only after the answer. With
    /// the preview turned off meanwhile, nothing comes back either.
    func testRestoreTextUsesTheProjectAskedAboutOrRefuses() async throws {
        let (seeded, alias) = try seeded()
        let restored = try await restore("\(alias) agrees.", try seeded.replyStore()) { _ in
            try seeded.library.renameProject(seeded.ellison, to: "Another name")
        }
        XCTAssertEqual(restored, "Maya Ellison agrees.")
        let preferences = previewOn()
        await assertRefused(.previewOff) {
            try await restore("\(alias) agrees.", try seeded.replyStore(), preferences: preferences) { _ in
                preferences.aiConnectorPreview = false
            }
        }
        await assertRefused(.projectGone) {
            try await restore("\(alias) agrees.", try seeded.replyStore()) { _ in
                try seeded.library.deleteProject(seeded.ellison, documents: .deleteDocuments)
            }
        }
    }

    /// The Project asked about is gone at the answer and another would be
    /// guessed now: refused, as the question never named that one.
    func testRestoreTextNeverRestoresWithANewGuess() async throws {
        let (guess, changeBeforeTheTap) = try WrongGuess.anotherPlaceBeforeTheTap()
        await assertRefused(.projectGone) {
            try await restore(guess.reply, try guess.store()) { _ in try changeBeforeTheTap() }
        }
    }

    /// A reply that seems to come from an Unfiled document is refused, and
    /// nothing asked or said holds its title: titles hold names as written.
    func testRestoreTextRefusesAnUnfiledDocumentWithoutItsTitle() async throws {
        let (core, storage) = try Fixture.core()
        try WrongGuess.copied(
            "Bob Hart wrote.", ["Bob Hart": "Client"], into: nil, title: "Letter to Bob Hart", core)
        let store = try RealCore.replyStore(storage: storage, keys: FixedVaultKeyStore())
        await assertRefused(.fromUnfiled) { try await restore("Client wrote.", store) }
        XCTAssertFalse(ShortcutFailure.fromUnfiled.localizedDescription.contains("Bob"))
    }

    /// Another Project's names leave the alias as it came.
    func testRestoreTextWithAnotherProjectKeepsTheAlias() async throws {
        let (seeded, alias) = try seeded()
        let restored = try await restore("\(alias) agrees.", project: seeded.harbour, try seeded.replyStore())
        XCTAssertEqual(restored, "\(alias) agrees.")
    }

    func testRestoreTextRefusesAProjectNoLongerThere() async throws {
        let (seeded, alias) = try seeded()
        let gone = ProjectID(rawValue: String(repeating: "0", count: 32))
        await assertRefused(.projectGone) {
            try await restore("\(alias) agrees.", project: gone, try seeded.replyStore())
        }
    }

    /// With no Project and an alias no copy for AI carried, nothing
    /// restores: never the last place copied from or the first Project, whose
    /// aliases may name other people (#1781).
    func testRestoreTextWithNoRecordedPlaceAsksForAProject() async throws {
        let (seeded, _) = try seeded()
        await assertRefused(.chooseProject) { try await restore("PERSON_99 agrees.", try seeded.replyStore()) }
    }

    func testRestoreTextRefusesWhileThePreviewIsOff() async throws {
        let (seeded, alias) = try seeded()
        await assertRefused(.previewOff) {
            try await restore("\(alias) agrees.", try seeded.replyStore(), preferences: Fixture.preferences())
        }
        XCTAssertEqual(
            ShortcutFailure.previewOff.localizedDescription, "Turn on AI connector (preview) in Settings")
    }

    // MARK: Pseudonymize text

    /// The text becomes a new document in the Project, opened and read,
    /// and the action returns nothing while it is not reviewed.
    func testPseudonymizeTextOpensANewDocumentForReviewAndReturnsNothingYet() async throws {
        let (seeded, _) = try seeded()
        let app = app(seeded)
        let before = Set(app.library.documents.map(\.id))

        await assertNeedsReview { try await app.addForReview(fromShortcut: self.text, into: seeded.ellison) }
        let opened = try XCTUnwrap(app.navigator.openDocument)
        XCTAssertFalse(before.contains(opened), "a new document")
        let model = try XCTUnwrap(app.openModel)
        XCTAssertEqual(model.snapshot.projectID, seeded.ellison)
        XCTAssertNotNil(model.snapshot.phase, "read as a paste is")
        XCTAssertTrue(model.snapshot.markdown.contains("Maya Ellison"), "nothing replaced without review")
    }

    /// Done-when: the action's output never holds an original, even where
    /// the Vault would count the new document Ready: below the name
    /// finder's floor its email is proposed (item 48), and an Unfiled paste
    /// with no names marked by hand is Ready once the user checked them.
    /// Once the user reviews it, Copy for AI's text, which the message
    /// points to, has aliases in place of the names.
    func testPseudonymizeTextReturnsNoOriginalEvenWhenTheVaultCountsItReady() async throws {
        let (seeded, _) = try seeded()
        let app = app(seeded)
        await assertNeedsReview { try await app.addForReview(fromShortcut: self.text, into: nil) }
        let model = try XCTUnwrap(app.openModel)
        XCTAssertNil(model.snapshot.projectID)
        let session = try seeded.session(model.id)
        XCTAssertThrowsError(try session.copyForAI(), "its email is proposed below the floor") { error in
            guard case CoreError.handOffRefused(.namesToDecide) = error else { return XCTFail("\(error)") }
        }

        _ = try session.scan(observer: TestObserver())
        _ = try session.propose([SampleDocument.Name(wording: "Maya Ellison", category: .person)])
        let reviewed = try session.replaceAllPending()
        XCTAssertEqual(reviewed.pendingCount, 0)
        let pseudonymized = try session.copyForAI().text
        XCTAssertFalse(pseudonymized.contains("Maya Ellison"))
        XCTAssertFalse(pseudonymized.contains("ann@example.com"))
    }

    func testPseudonymizeTextRefusesWhileThePreviewIsOffAndAddsNothing() async throws {
        let (seeded, _) = try seeded()
        let app = app(seeded, preview: false)
        let before = app.library.documents.map(\.id)
        do {
            try await app.addForReview(fromShortcut: text, into: seeded.ellison)
            XCTFail("refused")
        } catch {
            XCTAssertEqual(error as? ShortcutFailure, .previewOff)
        }
        XCTAssertEqual(app.library.documents.map(\.id), before)
        XCTAssertNil(app.navigator.openDocument)
    }

    private func assertNeedsReview(
        _ call: () async throws -> Void, file: StaticString = #filePath, line: UInt = #line
    ) async {
        do {
            try await call()
            XCTFail("the shortcut went on before review", file: file, line: line)
        } catch {
            XCTAssertEqual(error as? ShortcutFailure, .needsReview, "\(error)", file: file, line: line)
        }
    }
}
