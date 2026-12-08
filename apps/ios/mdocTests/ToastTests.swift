import XCTest
@testable import mdoc

/// A toast's Undo window (a delete happens when its toast ends): it
/// survives its view going, keeps its deadline when shown again, and an
/// action's own toast stays.
@MainActor
final class ToastTests: XCTestCase {
    /// A toast's view going (the Identities drawer closing) ends its wait,
    /// not the toast: the message stays for the screen still showing it.
    func testACancelledToastWaitLeavesTheToast() async {
        let wait = Task { await ToastPresenter.waitOut(ToastCountdown(start: .now, duration: 60)) }
        wait.cancel()
        let ranOut = await wait.value
        XCTAssertFalse(ranOut)
    }

    /// One shown again carries on the same clock: nothing left, it ends now.
    func testAToastWaitRunsOnItsOwnClock() async {
        let start = Date.now.addingTimeInterval(-10)
        let began = Date.now
        let ranOut = await ToastPresenter.waitOut(ToastCountdown(start: start, duration: 6))
        XCTAssertTrue(ranOut)
        XCTAssertLessThan(Date.now.timeIntervalSince(began), 1)
    }

    /// Undo's own toast ("Undid … · Redo") stays: the action's dismiss
    /// clears only the toast it was on.
    func testToastActionKeepsTheToastItShows() {
        var shown: ToastMessage? = ToastMessage(text: "12 replaced")
        let undo = ToastMessage(text: "12 replaced", actionTitle: "Undo") {
            shown = ToastMessage(text: "Undid Replace all", actionTitle: "Redo", action: {})
        }
        shown = undo
        Toast(message: undo) { if shown?.id == undo.id { shown = nil } }.perform()
        XCTAssertEqual(shown?.text, "Undid Replace all")
    }
}
