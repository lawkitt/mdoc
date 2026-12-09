import XCTest
@testable import mdoc

final class StorageTests: XCTestCase {
    func testFoldersAreOutOfBackupsAndProtected() throws {
        let storage = try Fixture.temporaryStorage()
        for area in MdocStorage.Area.allCases {
            let values = try storage.url(area).resourceValues(forKeys: [.isExcludedFromBackupKey])
            XCTAssertEqual(values.isExcludedFromBackup, true, "\(area) is in backups")
        }
        for folder in [storage.vault, storage.intake] {
            XCTAssertEqual(try folder.resourceValues(forKeys: [.isExcludedFromBackupKey]).isExcludedFromBackup, true)
        }
        let file = try storage.write(Data("text".utf8), named: "a.md", in: .handOff)
        let values = try file.resourceValues(forKeys: [.isExcludedFromBackupKey, .fileProtectionKey])
        XCTAssertEqual(values.isExcludedFromBackup, true)
        #if !targetEnvironment(simulator)
        // The Simulator reports every file as complete until first unlock.
        XCTAssertEqual(values.fileProtection, .complete)
        #endif
    }

    func testModelsKeepTheDefaultProtection() {
        XCTAssertNil(MdocStorage.Area.models.protection)
        XCTAssertEqual(MdocStorage.Area.intake.protection, .complete)
        XCTAssertEqual(MdocStorage.Area.ocr.protection, .complete)
    }

    func testImportCopyLeavesTheOriginal() throws {
        let storage = try Fixture.temporaryStorage()
        let source = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID().uuidString).pdf")
        try Data("%PDF".utf8).write(to: source)
        let copy = try storage.importCopy(of: source, in: .intake, named: "Contract")
        XCTAssertTrue(FileManager.default.fileExists(atPath: source.path))
        XCTAssertTrue(copy.path.hasPrefix(storage.url(.intake).path))
        XCTAssertEqual(copy.lastPathComponent, "Contract.pdf")
    }
}
