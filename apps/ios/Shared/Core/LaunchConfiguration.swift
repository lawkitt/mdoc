import Foundation

/// How this launch runs, read once from the process's arguments and
/// environment: every UI-test flag in one place (ADR 0104). A normal launch
/// has none of them.
struct LaunchConfiguration: Sendable, Equatable {
    /// Launch argument for UI tests: a separate, fresh storage root, the
    /// Vault key and preferences, and a device below the detector floor, so no
    /// model is needed; the seeded document is scanned with the structured
    /// rules.
    static let uiTestingArgument = "-mdoc-ui-testing"

    /// `-mdoc-ui-testing`.
    var isUITesting = false
    /// `MDOC_SEED_FILE`: the fixture a UI test imports at launch (a file, a
    /// Markdown file as pasted text, or a folder of JPEG pages as a scan).
    var seedFile: String?
    /// `MDOC_REAL_DOWNLOADS=1`: UI tests that need a model (OCR) download it
    /// for real; the others use a downloader that fetches nothing.
    var realDownloads = false
    /// `MDOC_UI_DETECTOR_TIER=1`: the UI survey and the device long-jobs
    /// test run at the detector tier instead of below the floor.
    var detectorTier = false
    /// `MDOC_SLOW_TOASTS=1`: the UI survey: a toast stays long enough to
    /// photograph, its countdown still, so its screen settles.
    var slowToasts = false
    /// `MDOC_KEEP_LIBRARY=1`: a relaunch in a UI test opens the test library
    /// as the last launch left it, to check what was saved.
    var keepsLibrary = false
    /// `MDOC_SHOW_TIPS=1`: a UI test of a hint sees every tip
    /// (`Tips.showAllTipsForTesting()`); the others see none.
    var showsTips = false
    /// `MDOC_UI_NOTICE`: the notice card's UI test gives the open document
    /// this import notice, since a phone's import seldom skips pages.
    var uiNotice: String?
    /// `MDOC_SEED_RESTORE=1`: the Restore extension's device test seeds a
    /// Project document and an Unfiled document, both reviewed
    /// (`UITestSeed.seedRestorePlaces`).
    var seedsRestorePlaces = false
    /// `MDOC_SEED_NAMES=1`: a Project, "Names check", with a letter
    /// reviewed into it, for its names list's UI test
    /// (`UITestSeed.seedNames`).
    var seedsNames = false
    /// `MDOC_SEED_KEEPER=1`: `seedFile` goes into a Project, "Keeper
    /// check", beside a note that replaced its email, for the hand-off
    /// refusal's UI test (`UITestSeed.seedKeeper`).
    var seedsKeeper = false
    /// `MDOC_UI_READINESS` (`changed` or `excluded`): every saved document
    /// reads as changed since its review, or excluded from AI. Only a
    /// computer makes either today, so the refusals' UI tests stand in.
    var uiReadiness: SavedReadiness?
    /// `MDOC_MARKED_LIFETIME` (seconds): a marked copy leaves the clipboard
    /// this soon instead of after ten minutes, so a UI test sees which
    /// copies are marked.
    var markedCopyLifetime: TimeInterval?

    init() {}

    /// A Release build reads none of them: the UI tests and the device
    /// scripts run Debug builds.
    init(arguments: [String], environment: [String: String]) {
        #if DEBUG
        isUITesting = arguments.contains(Self.uiTestingArgument)
        guard isUITesting else { return }
        seedFile = environment["MDOC_SEED_FILE"]
        slowToasts = environment["MDOC_SLOW_TOASTS"] == "1"
        realDownloads = environment["MDOC_REAL_DOWNLOADS"] == "1"
        detectorTier = environment["MDOC_UI_DETECTOR_TIER"] == "1"
        keepsLibrary = environment["MDOC_KEEP_LIBRARY"] == "1"
        showsTips = environment["MDOC_SHOW_TIPS"] == "1"
        uiNotice = environment["MDOC_UI_NOTICE"]
        seedsRestorePlaces = environment["MDOC_SEED_RESTORE"] == "1"
        seedsNames = environment["MDOC_SEED_NAMES"] == "1"
        seedsKeeper = environment["MDOC_SEED_KEEPER"] == "1"
        uiReadiness = switch environment["MDOC_UI_READINESS"] {
        case "changed": .changedSinceReview
        case "excluded": .excludedFromAI
        default: nil
        }
        markedCopyLifetime = environment["MDOC_MARKED_LIFETIME"].flatMap(TimeInterval.init)
        #endif
    }

    /// This process's launch, parsed on first use.
    static let current = LaunchConfiguration(
        arguments: ProcessInfo.processInfo.arguments, environment: ProcessInfo.processInfo.environment)

    /// Below the detector floor: the app offers no Find names, and only the
    /// UI tests' seed scans, with the structured rules.
    static let belowFloorMemory: UInt64 = 3 * 1_073_741_824

    /// The RAM the core plans models for: UI tests stand below the floor
    /// unless they ask for the detector tier.
    var physicalMemory: UInt64 {
        isUITesting && !detectorTier ? Self.belowFloorMemory : ProcessInfo.processInfo.physicalMemory
    }
}
