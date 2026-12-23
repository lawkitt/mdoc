import UIKit
import XCTest
@testable import mdoc

/// Restore with mdoc on the Vault (#1091 Decisions 20 and 37, Vault &
/// Projects item 10): the extension's handle and the app's on one folder,
/// as the two processes open it.
@MainActor
final class RestoreExtensionTests: XCTestCase {
    /// The seeded library, with the alias the shared quotation gave Maya
    /// Ellison.
    private func seeded() throws -> (Seeded, String) {
        let seeded = try Fixture.seeded()
        let quotation = try seeded.session(seeded.quotation).snapshot()
        let alias = try XCTUnwrap(quotation.candidates.first { $0.original == "Maya Ellison" }?.alias)
        return (seeded, alias)
    }

    /// The extension's sheet model over its own handle on the seeded Vault.
    private func extensionModel(_ seeded: Seeded, reply: String) throws -> RestoreViewModel {
        RestoreViewModel(store: try seeded.replyStore(), reply: reply)
    }

    private var manifestName: String { "manifest.enc" }

    /// Done-when (#1091 Testing Decisions, two handles on one folder): a
    /// reply the extension saves for the Project its copy went to writes only a
    /// reply file, never the manifest. The app sees it once it takes in
    /// the change, lists it on the Project's page and in its documents'
    /// Reply panes, and shows it restored.
    func testAReplySavedInTheExtensionShowsInTheAppRestored() throws {
        let (seeded, alias) = try seeded()
        let app = Fixture.app(seeded)
        app.open(seeded.letter)
        let letter = try XCTUnwrap(app.openModel)
        XCTAssertNil(letter.snapshot.reply)
        let manifest = seeded.storage.vault.appendingPathComponent(manifestName)
        let before = try Data(contentsOf: manifest)

        let sheet = try extensionModel(seeded, reply: "\(alias) agrees.")
        XCTAssertEqual(sheet.suggested, .project(seeded.ellison), "the Project the quotation was copied from")
        sheet.confirm()
        XCTAssertEqual(sheet.result?.text, "Maya Ellison agrees.")
        sheet.save()
        let saved = try XCTUnwrap(sheet.saved)
        XCTAssertNil(sheet.errorMessage)
        XCTAssertEqual(saved.title, "Reply to \(Letters.ellisonProject)")
        XCTAssertEqual(try Data(contentsOf: manifest), before, "the extension never writes the manifest")

        letter.refresh()
        XCTAssertTrue(letter.snapshot.replies.isEmpty, "nothing until the app takes it in")
        // As mdoc comes back to the foreground: the open document shows it.
        app.takeInChanges()
        XCTAssertEqual(app.library.replies(in: seeded.ellison).map(\.id), [saved.id])
        XCTAssertEqual(letter.snapshot.replies.map(\.id), [saved.id], "the Project's: every document in it lists it")
        XCTAssertEqual(letter.snapshot.reply?.id, saved.id)
        XCTAssertEqual(letter.snapshot.reply?.aliasText, "\(alias) agrees.")
        XCTAssertEqual(letter.snapshot.reply?.restored.text, "Maya Ellison agrees.")
        XCTAssertEqual(try app.library.restore(saved.id).get().text, "Maya Ellison agrees.")
        XCTAssertTrue(app.library.replies(in: seeded.harbour).isEmpty)

        // A document opened later, through a fresh handle, finds it too.
        let reopened = try self.reopened(seeded, seeded.quotation)
        XCTAssertEqual(reopened.snapshot().reply?.restored.text, "Maya Ellison agrees.")
    }

    /// #1781: a reply whose aliases no copy for AI carried picks no place,
    /// never the last copy or the first Project: the sheet asks.
    func testAReplyNoCopyCarriedAsksForItsPlace() throws {
        let (seeded, _) = try seeded()
        let sheet = try extensionModel(seeded, reply: "PERSON_99 agrees.")
        XCTAssertNil(sheet.selected)
        XCTAssertNil(sheet.result)
        XCTAssertEqual(sheet.errorMessage, "Choose the Project or document this text came from.")
        sheet.select(.project(seeded.ellison))
        XCTAssertNotNil(sheet.result)
    }

    /// #2032: one place left may be the wrong one, so it is only shown.
    /// Until the user confirms it nothing restores, copies or saves.
    func testAGuessedPlaceRestoresNothingUntilConfirmed() throws {
        for lease in try [WrongGuess.leaseDeleted(), WrongGuess.plainWord()] {
            let sheet = RestoreViewModel(store: try lease.store(), reply: lease.reply)
            XCTAssertEqual(sheet.suggested, .project(lease.guessed), lease.reply)
            XCTAssertNil(sheet.selected, lease.reply)
            XCTAssertNil(sheet.result, lease.reply)
            XCTAssertNil(sheet.errorMessage, lease.reply)
            let pasteboard = UIPasteboard.withUniqueName()
            defer { UIPasteboard.remove(withName: pasteboard.name) }
            sheet.copy(to: pasteboard)
            sheet.save()
            XCTAssertNil(pasteboard.string)
            XCTAssertNil(sheet.saved)

            sheet.confirm()
            XCTAssertNil(sheet.suggested)
            XCTAssertEqual(sheet.selected, .project(lease.guessed))
            XCTAssertEqual(sheet.result?.text, lease.wrong, "what an unasked restore read")
        }
    }

    /// Picking another place is the tap too: the guess never restores.
    func testPickingAPlaceInsteadOfTheGuessRestoresWithItOnly() throws {
        let (seeded, alias) = try seeded()
        let sheet = try extensionModel(seeded, reply: "\(alias) agrees.")
        XCTAssertNotNil(sheet.suggested)
        sheet.select(.project(seeded.harbour))
        XCTAssertNil(sheet.suggested)
        XCTAssertEqual(sheet.result?.text, "\(alias) agrees.")
    }

    /// The Vault changed while the sheet waited for the tap: the place shown
    /// restores by its id, renamed or not, and one deleted is refused,
    /// never guessed again.
    func testTheTapRestoresWithThePlaceShownOrRefuses() throws {
        let (seeded, alias) = try seeded()
        let renamed = try extensionModel(seeded, reply: "\(alias) agrees.")
        let deleted = try extensionModel(seeded, reply: "\(alias) agrees.")
        try seeded.library.renameProject(seeded.ellison, to: "Another name")
        renamed.confirm()
        XCTAssertEqual(renamed.result?.text, "Maya Ellison agrees.")

        try seeded.library.deleteProject(seeded.ellison, documents: .deleteDocuments)
        deleted.confirm()
        XCTAssertNil(deleted.result)
        XCTAssertEqual(deleted.errorMessage?.contains(seeded.ellison.rawValue), false, "said in words")
        deleted.save()
        XCTAssertNil(deleted.saved)
    }

    /// A document shown as Unfiled and moved into a Project before the tap,
    /// or before Save, would restore and save with that Project's names,
    /// which the sheet never showed: refused.
    func testADocumentMovedIntoAProjectMeanwhileIsRefused() throws {
        let (core, storage) = try Fixture.core()
        let letter = try WrongGuess.copied("Bob Hart wrote.", ["Bob Hart": "Client"], into: nil, core)
        let harbour = try Fixture.createProject("Harbour", in: core)
        let store = { try RealCore.replyStore(storage: storage, keys: FixedVaultKeyStore()) }
        let waiting = RestoreViewModel(store: try store(), reply: "Client agreed.")
        guard case .document = waiting.suggested else { return XCTFail("\(String(describing: waiting.suggested))") }
        let restored = RestoreViewModel(store: try store(), reply: "Client agreed.")
        restored.confirm()
        XCTAssertEqual(restored.result?.text, "Bob Hart agreed.")

        _ = try core.library.moveDocument(letter, to: .existing(harbour), agreed: [])
        try core.library.saveChanges()
        waiting.confirm()
        XCTAssertNil(waiting.result)
        XCTAssertNil(waiting.selected, "to choose again")
        XCTAssertNotNil(waiting.errorMessage)
        restored.save()
        XCTAssertNil(restored.saved)
        XCTAssertNotNil(restored.errorMessage)
        XCTAssertFalse(restored.places.contains(.document(letter)), "no longer offered as Unfiled")
        XCTAssertNil(restored.selected, "to choose again")
    }

    /// The place shown is gone at the tap and another would be guessed now:
    /// refused, as the user never saw that one.
    func testTheTapNeverRestoresWithANewGuess() throws {
        let (guess, changeBeforeTheTap) = try WrongGuess.anotherPlaceBeforeTheTap()
        let sheet = RestoreViewModel(store: try guess.store(), reply: guess.reply)
        XCTAssertEqual(sheet.suggested, .project(guess.guessed))
        try changeBeforeTheTap()
        sheet.confirm()
        XCTAssertNil(sheet.result, "restored: \(sheet.result?.text ?? "")")
    }

    /// A restore that failed for a moment, as while the phone is locked,
    /// works when the same place is picked again.
    func testPickingTheSamePlaceAgainRetriesAFailedRestore() throws {
        let (seeded, alias) = try seeded()
        let sheet = RestoreViewModel(
            store: LockedOnceReplyStore(try seeded.replyStore()), reply: "\(alias) agrees.")
        sheet.confirm()
        XCTAssertNil(sheet.result)
        sheet.select(.project(seeded.ellison))
        XCTAssertEqual(sheet.result?.text, "Maya Ellison agrees.")
    }

    func testPickingAnotherPlaceRestoresWithItsNamesOnly() throws {
        let (seeded, alias) = try seeded()
        let sheet = try extensionModel(seeded, reply: "\(alias) agrees.")
        sheet.select(.project(seeded.harbour))
        XCTAssertEqual(sheet.selected, .project(seeded.harbour))
        XCTAssertEqual(sheet.selectedName, Letters.harbourProject)
        XCTAssertEqual(sheet.result?.text, "\(alias) agrees.")
        XCTAssertEqual(sheet.result?.unresolvedCount, 1)
    }

    /// Copied says the restored text shown was copied: another place's
    /// restored text is not, so the button reads Copy again. Saved goes
    /// too: the reply is not saved with the new place yet.
    func testCopiedAndSavedGoWhenThePlaceChanges() throws {
        let (seeded, alias) = try seeded()
        let sheet = try extensionModel(seeded, reply: "\(alias) agrees.")
        sheet.confirm()
        let pasteboard = UIPasteboard.withUniqueName()
        defer { UIPasteboard.remove(withName: pasteboard.name) }
        sheet.copy(to: pasteboard)
        XCTAssertTrue(sheet.copied)
        XCTAssertEqual(pasteboard.string, "Maya Ellison agrees.")
        sheet.save()
        XCTAssertNotNil(sheet.saved)
        XCTAssertTrue(sheet.copied, "saving copies nothing new")
        sheet.select(.project(seeded.ellison))
        XCTAssertTrue(sheet.copied, "the same place, the same text")
        sheet.select(.project(seeded.harbour))
        XCTAssertFalse(sheet.copied)
        XCTAssertNil(sheet.saved)
        sheet.copy(to: pasteboard)
        XCTAssertEqual(pasteboard.string, "\(alias) agrees.")
    }

    /// The extension never makes the Vault: before the app has, it says so
    /// and leaves no folder behind.
    func testAVaultNotMadeYetIsRefused() throws {
        let storage = try Fixture.temporaryStorage()
        try FileManager.default.removeItem(at: storage.vault)
        XCTAssertThrowsError(try RealCore.replyStore(storage: storage, keys: FixedVaultKeyStore()))
        XCTAssertFalse(FileManager.default.fileExists(atPath: storage.vault.path))
        guard case .failed(let message) = RestoreSheet.make(text: "PERSON_1", store: {
            try RealCore.replyStore(storage: storage, keys: FixedVaultKeyStore())
        }) else {
            return XCTFail("refused")
        }
        XCTAssertEqual(message, "Open mdoc first: it has nothing to restore with yet.")
    }

    /// Document `id` opened through a fresh app handle on the same Vault.
    private func reopened(_ seeded: Seeded, _ id: DocumentID) throws -> any mdoc.DocumentSession {
        try seeded.library.saveChanges()
        let library = try RealLibrary(storage: seeded.storage, keys: FixedVaultKeyStore(), setup: nil)
        let vaultID = try XCTUnwrap((try seeded.session(id) as? RealSession)?.vaultID)
        return try library.session(for: DocumentID(rawValue: vaultID))
    }
}
