import MdocFFI
import XCTest
@testable import mdoc

/// A phone's scan speed (ADR 0120): one timed too slow stops offering Find
/// names rather than scanning with the rules alone. The core's own tests
/// cover the stall guard, the free-memory check, the ceiling and when to
/// pause.
@MainActor
final class ScanTimeTests: XCTestCase {

    /// The detector is timed once it installs. A phone found too slow does
    /// not run the scan that asked for setup, and its open documents stop
    /// offering Find names rather than scanning with the rules alone.
    func testAPhoneTimedTooSlowStopsFindingNames() async throws {
        let setup = FakeSetup(memory: Fixture.detectorTier)
        setup.timesTooSlow = true
        let model = SetupViewModel(
            setup: setup, downloader: FakeModelDownloader(seconds: 0), network: FakeNetwork(.wifi),
            jobs: LongJobRunner(background: NoBackgroundContinuation()), preferences: Fixture.preferences())
        let (core, storage) = try Fixture.core()
        let real = try core.library.importDocument(.text("Ann Lee signed.\n"), title: "Note", into: nil)
        _ = try real.recognize(observer: TestObserver())
        let document = DocumentViewModel(
            session: real, jobs: LongJobRunner(background: NoBackgroundContinuation()), storage: storage,
            canFindNames: { model.snapshot.tier == .detector })
        XCTAssertTrue(document.findsNames)
        var continued = false
        model.download { continued = true }
        await model.waitForDownload()
        XCTAssertEqual(model.snapshot.belowFloor, .speed)
        XCTAssertFalse(continued, "the scan that asked for setup does not run")
        XCTAssertFalse(document.findsNames)
        XCTAssertTrue(document.showsBelowFloorNote)
    }
}
