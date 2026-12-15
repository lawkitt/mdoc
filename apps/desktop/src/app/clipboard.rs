//! The app's clipboard writes, counted, so a write that finishes late (a
//! copy from the source pane waiting for its pages) can tell whether the
//! clipboard was written since it was asked for and drop itself rather than
//! land over what the user copied since (#1561). Every write the app makes
//! goes through [`write`]; the editor's copies are counted by the host's
//! copy check ([`note_write`]). The system's own change count (macOS
//! `NSPasteboard.changeCount`, Windows `GetClipboardSequenceNumber`) also
//! catches a write from anywhere else, another app's included. Reading it
//! reads no clipboard content.
use gpui::{App, ClipboardItem};
use std::cell::Cell;

thread_local! {
    /// Writes the app has made; the UI thread makes them all.
    static WRITES: Cell<u64> = const { Cell::new(0) };
}

/// Put `item` on the clipboard, counted.
pub(crate) fn write(cx: &mut App, item: ClipboardItem) {
    note_write();
    cx.write_to_clipboard(item);
}

/// Count a write made elsewhere: the editor's Copy and Cut.
pub(crate) fn note_write() {
    WRITES.with(|writes| writes.set(writes.get() + 1));
}

/// Where the clipboard stood when a late write was asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    writes: u64,
    changes: Option<i64>,
}

/// The clipboard as it stands now.
pub(crate) fn stamp() -> Stamp {
    Stamp {
        writes: WRITES.with(Cell::get),
        changes: change_count(),
    }
}

/// The system's count of clipboard changes; `None` where there is none to
/// read, and in tests, which never ask the OS.
#[cfg(all(target_os = "macos", not(test)))]
#[allow(unsafe_code)] // NSPasteboard.changeCount (#1561).
fn change_count() -> Option<i64> {
    use objc2::{class, msg_send, runtime::AnyObject};
    // SAFETY: class methods and a read-only property of AppKit's shared
    // pasteboard, on the main thread the UI runs on; no content is read.
    unsafe {
        let board: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
        if board.is_null() {
            return None;
        }
        let count: isize = msg_send![board, changeCount];
        Some(count as i64)
    }
}

#[cfg(all(windows, not(test)))]
#[allow(unsafe_code)] // GetClipboardSequenceNumber (#1561).
fn change_count() -> Option<i64> {
    // SAFETY: no pointers; it reads the clipboard's sequence number only.
    let count = unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() };
    (count != 0).then_some(i64::from(count))
}

#[cfg(any(test, not(any(target_os = "macos", windows))))]
fn change_count() -> Option<i64> {
    None
}
