import LinkPresentation
import PDFKit
import UIKit
import XCTest
@testable import mdoc

@MainActor
final class DocumentViewModelTests: XCTestCase {
    /// The seeded letter, or another of `Fixture.seeded()`'s documents.
    private func model(
        _ pick: (Seeded) -> DocumentID = \.letter, memory: UInt64 = Fixture.belowFloor,
        findsNames: Bool = true, slow seconds: Double? = nil
    ) throws -> (DocumentViewModel, Seeded) {
        let seeded = try Fixture.seeded(memory: memory)
        return (try seeded.model(pick(seeded), findsNames: findsNames, slow: seconds), seeded)
    }

    /// A new document of its own Project on a fresh core, not yet read.
    private func imported(
        _ source: (MdocStorage) throws -> ImportSource, title: String = "Note", memory: UInt64 = Fixture.belowFloor,
        findsNames: Bool = true
    ) throws -> DocumentViewModel {
        let (core, storage) = try Fixture.core(memory: memory)
        let session = try core.library.importDocument(try source(storage), title: title, into: nil)
        return DocumentViewModel(
            session: session, jobs: LongJobRunner(background: NoBackgroundContinuation()), storage: storage,
            findsNames: findsNames)
    }

    /// The system shows a continued task's title outside the app, so a
    /// document job never puts the document's title there.
    func testBackgroundTaskTitlesNeverNameTheDocument() async throws {
        let title = "Halvorsen v. Okonkwo"
        let (core, storage) = try Fixture.core(memory: Fixture.belowFloor)
        let session = try core.library.importDocument(
            .text(Letters.quotation), title: title, into: nil)
        let background = RecordingContinuation()
        let model = DocumentViewModel(
            session: session, jobs: LongJobRunner(background: background), storage: storage)
        await model.recognize()
        await model.findNames()
        XCTAssertEqual(background.titles, ["Recognizing a document", "Finding names"])
        XCTAssertFalse(background.titles.contains { $0.contains(title) })
    }

    func testShareNeedsAFinishedReview() throws {
        let (model, _) = try model()
        let maya = try XCTUnwrap(model.snapshot.candidates.first { $0.original == "Maya Ellison" })
        model.share(asFile: false)
        XCTAssertNil(model.share)
        XCTAssertEqual(
            model.refusal,
            .namesToDecide(names: model.identityCounts.toReview, proposals: model.snapshot.pendingCount))
        XCTAssertNil(model.errorMessage)
        model.refusal = nil
        model.replaceAllPending()
        model.share(asFile: false)
        // The text travels with the file's neutral name, without `.md`, as
        // the share preview.
        let item = try XCTUnwrap(model.share?.items.first as? TitledText)
        XCTAssertNeutralShareName(item.title)
        XCTAssertTrue(item.text.contains(maya.alias))
        XCTAssertFalse(item.text.contains("Maya Ellison"))
        // Save to Files gets the same text as a .md file.
        let file = try XCTUnwrap(item.file)
        XCTAssertEqual(file.pathExtension, "md")
        XCTAssertEqual(try String(contentsOf: file, encoding: .utf8), item.text)
    }

    /// A title that names someone never leaves (#1188, #1205): Share as
    /// text's subject and preview title are the file's neutral name
    /// without `.md`, and neither they nor Share as file's name, nor a
    /// menu's Share, hold an original from the document, an alias, or any
    /// word of the title, Clara Moss's too, whom no review saw.
    func testShareCarriesNoOriginalInItsSubjectPreviewTitleOrFileName() throws {
        let seeded = try Fixture.seeded()
        let title = "Maya Ellison v Brightwater Joinery Ltd, for Clara Moss"
        let session = try seeded.library.importDocument(.text(Letters.letter), title: title, into: seeded.ellison)
        _ = try session.recognize(observer: TestObserver())
        _ = try session.propose(Letters.names)
        let model = try seeded.model(session.id)
        model.replaceAllPending()
        XCTAssertEqual(model.snapshot.title, title, "the title holds its names as written")
        let aliases = model.snapshot.candidates.map(\.alias)
        let titleWords = title.lowercased().split { !$0.isLetter && !$0.isNumber }.map(String.init)
        let originals = Set(model.snapshot.candidates.map(\.original) + Letters.names.map(\.wording) + aliases)
        func assertNoOriginal(_ carried: String, _ what: String) {
            for original in originals where carried.contains(original) {
                XCTFail("\(what) holds \(original): \(carried)")
            }
            for word in titleWords where word.contains(where: \.isLetter) && carried.lowercased().contains(word) {
                XCTFail("\(what) holds \(word) of the title: \(carried)")
            }
        }

        model.share(asFile: false)
        let item = try XCTUnwrap(model.share?.items.first as? TitledText)
        let file = try XCTUnwrap(item.file)
        let controller = UIActivityViewController(activityItems: [item], applicationActivities: nil)
        let preview = try XCTUnwrap(item.activityViewControllerLinkMetadata(controller)?.title)
        XCTAssertNeutralShareName(preview)
        XCTAssertEqual(file.lastPathComponent, "\(preview).md")
        assertNoOriginal(preview, "the preview title")
        assertNoOriginal(file.lastPathComponent, "the file's name")
        for type: UIActivity.ActivityType? in [nil, .mail, .message, .airDrop, TitledText.saveToFiles] {
            let subject = item.activityViewController(controller, subjectForActivityType: type)
            XCTAssertEqual(subject, preview, "the subject for \(type?.rawValue ?? "any app")")
            assertNoOriginal(subject, "the subject for \(type?.rawValue ?? "any app")")
        }

        model.share(asFile: true)
        let shared = try XCTUnwrap(model.share?.items.first as? URL)
        XCTAssertEqual(shared.lastPathComponent, "\(preview).md")
        assertNoOriginal(shared.lastPathComponent, "Share as file's name")

        // A row's or the title menu's Share goes through the same share.
        let menu = try XCTUnwrap(Fixture.app(seeded).shareItems(for: session.id)?.items.first as? TitledText)
        assertNoOriginal(menu.activityViewController(controller, subjectForActivityType: .mail), "a menu Share's subject")
        assertNoOriginal(try XCTUnwrap(menu.activityViewControllerLinkMetadata(controller)?.title), "a menu Share's preview title")
    }

    /// Not now on the name finder's download marks what the rules find, once,
    /// before any download (#1153): a pasted document's email address. Names
    /// need the name finder, so the document stays unscanned, Find names
    /// stays, the note says why, and it is not Ready for Copy for AI.
    func testNotNowMarksAPastedEmailAddressBeforeAnyDownload() async throws {
        let (core, storage) = try Fixture.core(memory: Fixture.detectorTier)
        let session = try core.library.importDocument(
            .text("Ann Lee wrote from ann.lee@example.com today."), title: "Note", into: nil)
        let model = DocumentViewModel(
            session: session, jobs: LongJobRunner(background: NoBackgroundContinuation()), storage: storage)
        await model.recognize()
        await model.findNames()
        XCTAssertEqual(model.setupNeeds, .detector)
        XCTAssertTrue(model.snapshot.candidates.isEmpty)
        XCTAssertFalse(model.showsRulesOnlyNote)

        model.skipSetup()
        XCTAssertFalse(model.needsSetup)
        let marked = model.snapshot.candidates.filter { $0.state == .proposed }
        XCTAssertEqual(marked.map(\.original), ["ann.lee@example.com"])
        XCTAssertEqual(marked.first?.category, .email)
        XCTAssertEqual(model.snapshot.phase, .unscanned)
        XCTAssertEqual(model.primaryAction, .findNames)
        XCTAssertTrue(model.showsRulesOnlyNote)
        XCTAssertNil(model.errorMessage)

        // Once: Find names asks again, and a second Not now adds nothing.
        await model.findNames()
        XCTAssertTrue(model.needsSetup)
        model.skipSetup()
        XCTAssertEqual(model.snapshot.candidates.count, marked.count)

        // Replaced, it saves; but no names were looked for, so it is not Ready.
        model.replaceAllPending()
        XCTAssertEqual(model.primaryAction, .findNames)
        XCTAssertThrowsError(try session.copyForAI())
        let real = try XCTUnwrap(session as? RealSession)
        try real.saveChanges()
        let library = try XCTUnwrap(core.library as? RealLibrary)
        let id = try XCTUnwrap(real.vaultID)
        XCTAssertNotEqual(try library.vault.readiness(id: id), .ready)
    }

    /// A locked DOCX asks for its password in place of an error, asks again
    /// after a wrong one, and imports with the right one. The password is
    /// in none of the app's files afterwards.
    func testALockedDocxAsksForItsPasswordUntilItUnlocks() async throws {
        var storage: MdocStorage?
        let model = try imported(
            {
                storage = $0
                return try .file(Fixture.copy("tests/fixtures/locked-office/comments-locked.docx", into: $0), .docx)
            },
            title: "Locked")
        await model.recognize()
        XCTAssertEqual(model.passwordPrompt, .needed)
        XCTAssertNil(model.errorMessage)
        XCTAssertNil(model.snapshot.phase)
        await model.unlock(password: "petrov-2026")
        XCTAssertEqual(model.passwordPrompt, .wrong)
        XCTAssertNil(model.errorMessage)
        await model.unlock(password: "Petrov-2026")
        XCTAssertNil(model.passwordPrompt)
        XCTAssertNil(model.errorMessage)
        XCTAssertEqual(model.snapshot.phase, .unscanned)
        XCTAssertFalse(model.snapshot.markdown.isEmpty)
        let unlocked = try XCTUnwrap(model.unlockedDocx)
        // This URL has no file. Rendering the open document must use its
        // import's unlock, and the PDFKit page must have text.
        let missing = try XCTUnwrap(storage).root.appendingPathComponent("missing.docx")
        let own = try XCTUnwrap(storage).root
        let before = Self.temporaryFiles(keeping: own)
        let result = await RenderedDocx.render(.file(missing), unlocked: unlocked)
        XCTAssertEqual(Self.temporaryFiles(keeping: own), before)
        XCTAssertNil(result.unlocked)
        guard case .ready(let original) = result.rendering else {
            return XCTFail("The unlocked document should render its Original")
        }
        let page = try XCTUnwrap(PDFDocument(data: original.pdf)?.page(at: 0))
        XCTAssertFalse(try XCTUnwrap(page.string).isEmpty)
        XCTAssertNotNil(original.comments.marker(of: "0"))
        let closedPane = model.docxUnlockBinding
        model.closeOriginal()
        closedPane.wrappedValue = unlocked
        XCTAssertNil(model.unlockedDocx)
        guard case .docx(let source) = model.snapshot.original,
              case .password(.needed) = await RenderedDocx.render(source).rendering else {
            return XCTFail("Reopening the Original should ask for the password again")
        }
        let reopened = await RenderedDocx.render(source, password: "Petrov-2026")
        guard case .ready = reopened.rendering else {
            return XCTFail("The Original should render after unlocking from its card")
        }
        XCTAssertNotNil(reopened.unlocked)
        XCTAssertEqual(Self.temporaryFiles(keeping: own), before)
        let root = try XCTUnwrap(storage).root
        let savedFiles = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)?
            .compactMap { $0 as? URL } ?? []
        for file in savedFiles where (try? file.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true {
            let bytes = try Data(contentsOf: file)
            XCTAssertNil(bytes.range(of: Data("Petrov-2026".utf8)), file.lastPathComponent)
        }
    }

    /// A locked PDF asks for its password as a locked DOCX does, and the
    /// password that imports it unlocks its Original in memory too, until
    /// the document is left. Opened again, the Original's own card unlocks
    /// it, drawing its page with nothing written to the temporary folder.
    /// The password is in none of the app's files afterwards.
    func testALockedPdfAsksForItsPasswordUntilItUnlocks() async throws {
        let password = "Petrov-2026"
        var storage: MdocStorage?
        let model = try imported(
            {
                storage = $0
                return try .file(Fixture.copy("tests/fixtures/pdf-source/comments-aes256.pdf", into: $0), .pdf)
            },
            title: "Locked")
        await model.recognize()
        XCTAssertEqual(model.passwordPrompt, .needed)
        XCTAssertNil(model.errorMessage)
        await model.unlock(password: "petrov-2026")
        XCTAssertEqual(model.passwordPrompt, .wrong)
        XCTAssertNil(model.errorMessage)
        XCTAssertNil(model.unlockedOriginal)
        await model.unlock(password: password)
        XCTAssertNil(model.passwordPrompt)
        XCTAssertNil(model.errorMessage)
        XCTAssertEqual(model.snapshot.phase, .unscanned)
        XCTAssertFalse(model.snapshot.markdown.isEmpty)
        let original = try XCTUnwrap(model.unlockedOriginal)
        XCTAssertFalse(original.isLocked)
        XCTAssertGreaterThan(original.pageCount, 0)
        let closedPane = model.pdfUnlockAction
        model.closeOriginal()
        XCTAssertFalse(closedPane(password))
        XCTAssertNil(model.unlockedOriginal)
        let reopened = DocumentViewModel(
            session: model.session, jobs: LongJobRunner(background: NoBackgroundContinuation()),
            storage: try XCTUnwrap(storage))
        XCTAssertNil(reopened.unlockedOriginal)
        XCTAssertFalse(reopened.unlockOriginal(password: "petrov-2026"))
        XCTAssertNil(reopened.unlockedOriginal)
        let own = try XCTUnwrap(storage).root
        let before = Self.temporaryFiles(keeping: own)
        XCTAssertTrue(reopened.pdfUnlockAction(password))
        let page = try XCTUnwrap(reopened.unlockedOriginal?.page(at: 0))
        XCTAssertGreaterThan(page.thumbnail(of: CGSize(width: 200, height: 280), for: .mediaBox).size.width, 0)
        XCTAssertEqual(Self.temporaryFiles(keeping: own), before)
        let root = try XCTUnwrap(storage).root
        let files = FileManager.default.enumerator(at: root, includingPropertiesForKeys: nil)?
            .compactMap { $0 as? URL } ?? []
        for file in files where (try? file.resourceValues(forKeys: [.isRegularFileKey]))?.isRegularFile == true {
            let bytes = try Data(contentsOf: file)
            XCTAssertNil(bytes.range(of: Data(password.utf8)), file.lastPathComponent)
        }
    }

    /// Every path under the temporary folder except other tests' libraries.
    /// Test classes run at the same time and each writes its own library
    /// under `mdoc-tests/`, so comparing the whole folder fails at random.
    /// `own` (this test's library) stays in the set, so a file the render
    /// writes anywhere it shouldn't still shows up.
    private static func temporaryFiles(keeping own: URL) -> Set<String> {
        let temporary = FileManager.default.temporaryDirectory.resolvingSymlinksInPath()
        let libraries = temporary.appendingPathComponent("mdoc-tests", isDirectory: true).path + "/"
        let ownPath = own.resolvingSymlinksInPath().path
        let found = FileManager.default.enumerator(at: temporary, includingPropertiesForKeys: nil)?
            .compactMap { ($0 as? URL)?.resolvingSymlinksInPath().path } ?? []
        return Set(found.filter { !$0.hasPrefix(libraries) || $0.hasPrefix(ownPath) })
    }

    func testSafeFileNameDropsPathSeparators() {
        XCTAssertEqual(DocumentViewModel.safeFileName("a/b:c.md"), "a-b-c.md")
    }
}

/// Records the title of every continued task a job asks for.
private final class RecordingContinuation: BackgroundContinuation, @unchecked Sendable {
    private(set) var titles: [String] = []

    @MainActor
    func begin(title: String, expire: @escaping @Sendable () -> Void) -> any BackgroundLease {
        titles.append(title)
        return NoBackgroundContinuation().begin(title: title, expire: expire)
    }
}
