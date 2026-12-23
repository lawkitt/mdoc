import XCTest
@testable import mdoc

/// A toast's Undo window (a delete happens when its toast ends): it
/// survives its view going.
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
}
