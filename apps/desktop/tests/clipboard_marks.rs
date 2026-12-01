//! What the platform writes for a marked copy and for a clean one: the
//! marks that keep it out of Win+V history and cloud sync on Windows, and
//! out of Universal Clipboard and clipboard managers on macOS. Which copies
//! the app marks is `workspace/tests/review/hand_copies.rs`'s.
//!
//! The user's clipboard is never touched: the process gets a window station
//! of its own on Windows, and a private pasteboard in place of the general
//! one on macOS. AppKit needs the main thread, so there is no libtest
//! harness; `main` answers nextest's `--list`.

#![allow(unsafe_code)] // Win32 and AppKit clipboard calls (#897).

#[cfg(any(target_os = "macos", windows))]
const NAME: &str = "a_marked_copy_carries_the_platforms_marks_and_a_clean_one_none";

fn main() {
    #[cfg(any(target_os = "macos", windows))]
    {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let has = |flag: &str| args.iter().any(|arg| arg == flag);
        if has("--list") {
            if !has("--ignored") {
                println!("{NAME}: test");
            }
            return;
        }
        // `cargo test <filter>` runs this binary too.
        let filters: Vec<_> = args.iter().filter(|arg| !arg.starts_with('-')).collect();
        if filters.is_empty() || filters.iter().any(|filter| NAME.contains(filter.as_str())) {
            run();
            println!("test {NAME} ... ok");
        }
    }
}

#[cfg(any(target_os = "macos", windows))]
fn run() {
    use gpui::ClipboardItem;

    let own = os::OwnClipboard::new();
    // Made after it, so it can only reach the clipboard above.
    let platform = gpui_platform::current_platform(true);
    let (before, clean) = ("PERSON_1 met ORG_1", "PERSON_2 called");
    let marked = "Anna Petrova встретила Северный мост";
    let text = || platform.read_from_clipboard().and_then(|item| item.text());

    platform.write_to_clipboard(ClipboardItem::new_string(before.into()));
    assert_eq!(text().as_deref(), Some(before));
    own.assert_unmarked();

    platform.write_to_clipboard(ClipboardItem::new_string_with_metadata(
        marked.into(),
        os::TAG.into(),
    ));
    assert_eq!(text().as_deref(), Some(marked));
    own.assert_marked();

    // Nothing of the mark outlives it, and a copy with other metadata (the
    // editor's own) is no marked copy.
    for item in [
        ClipboardItem::new_string(clean.into()),
        ClipboardItem::new_string_with_metadata(clean.into(), r#"{"mdoc":"other"}"#.into()),
    ] {
        platform.write_to_clipboard(item);
        assert_eq!(text().as_deref(), Some(clean));
        own.assert_unmarked();
    }
}

#[cfg(windows)]
mod os {
    pub use gpui_windows::CONCEALED_CLIPBOARD_METADATA as TAG;
    use std::{fs::File, ptr::null};
    use windows_sys::{
        Win32::{
            Foundation::{GENERIC_ALL, HGLOBAL},
            System::{
                DataExchange::{
                    CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
                },
                Memory::{GlobalLock, GlobalSize, GlobalUnlock},
                StationsAndDesktops::{
                    CreateDesktopW, CreateWindowStationW, GetProcessWindowStation,
                    SetProcessWindowStation, SetThreadDesktop,
                },
            },
        },
        core::w,
    };

    /// A non-interactive window station, which has its own clipboard.
    pub struct OwnClipboard {
        /// Windows names an unprivileged process's station after its logon,
        /// so a second run beside this one gets the same station.
        _turn: File,
    }

    impl OwnClipboard {
        pub fn new() -> Self {
            let turn =
                File::create(std::env::temp_dir().join("mdoc-clipboard-marks.lock")).unwrap();
            turn.lock().unwrap();
            let last = std::io::Error::last_os_error;
            // SAFETY: null names and attributes ask for the defaults, and
            // this thread has no windows or hooks yet.
            unsafe {
                let users = GetProcessWindowStation();
                let station = CreateWindowStationW(null(), 0, GENERIC_ALL, null());
                assert!(!station.is_null(), "{}", last());
                assert_ne!(SetProcessWindowStation(station), 0, "{}", last());
                let desktop =
                    CreateDesktopW(w!("mdoc-test"), null(), null(), 0, GENERIC_ALL, null());
                assert!(!desktop.is_null(), "{}", last());
                assert_ne!(SetThreadDesktop(desktop), 0, "{}", last());
                assert_ne!(GetProcessWindowStation(), users, "the user's clipboard");
            }
            Self { _turn: turn }
        }

        pub fn assert_marked(&self) {
            let [monitors, history, cloud] = marks();
            assert!(monitors.is_some(), "monitors skip it");
            assert_eq!(history, Some(0u32.to_ne_bytes().into()), "not in Win+V");
            assert_eq!(cloud, Some(0u32.to_ne_bytes().into()), "not synced");
        }

        pub fn assert_unmarked(&self) {
            assert_eq!(marks(), [None, None, None]);
        }
    }

    /// The clipboard's data in the formats Windows reads to leave a copy
    /// out of clipboard monitors, its history and the cloud.
    fn marks() -> [Option<Vec<u8>>; 3] {
        // SAFETY: the data is read while locked, with the clipboard open.
        unsafe {
            assert_ne!(OpenClipboard(std::ptr::null_mut()), 0);
            let data = [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("CanUploadToCloudClipboard"),
            ]
            .map(|name| {
                let data = GetClipboardData(RegisterClipboardFormatW(name)) as HGLOBAL;
                let bytes = (!data.is_null()).then(|| GlobalLock(data))?;
                assert!(!bytes.is_null());
                let copy = std::slice::from_raw_parts(bytes.cast::<u8>(), GlobalSize(data));
                let copy = copy.to_vec();
                GlobalUnlock(data);
                Some(copy)
            });
            CloseClipboard();
            data
        }
    }
}

#[cfg(target_os = "macos")]
mod os {
    pub use gpui_macos::CONCEALED_CLIPBOARD_METADATA as TAG;
    use objc2::{
        class,
        ffi::NSUInteger,
        msg_send,
        rc::Retained,
        runtime::{AnyClass, AnyObject, Bool, Imp, Sel},
        sel,
    };
    use std::{
        cell::Cell,
        ffi::CStr,
        mem::transmute,
        sync::{
            OnceLock,
            atomic::{AtomicPtr, Ordering},
        },
    };

    /// `NSPasteboardContentsCurrentHostOnly`: not in Universal Clipboard.
    const THIS_MAC_ONLY: NSUInteger = 1;

    static PRIVATE: AtomicPtr<AnyObject> = AtomicPtr::new(std::ptr::null_mut());
    static PREPARE: OnceLock<Imp> = OnceLock::new();
    thread_local! {
        /// The options of the last `prepareForNewContentsWithOptions:`.
        static OPTIONS: Cell<Option<NSUInteger>> = const { Cell::new(None) };
    }

    extern "C-unwind" fn private_pasteboard(_: &AnyClass, _: Sel) -> *mut AnyObject {
        PRIVATE.load(Ordering::Relaxed)
    }

    /// Records the options, which no one can read back, then prepares.
    extern "C-unwind" fn prepare(this: &AnyObject, sel: Sel, options: NSUInteger) -> isize {
        OPTIONS.set(Some(options));
        let original = PREPARE.get().expect("set before this is called");
        // SAFETY: the method's own implementation, with its signature.
        unsafe {
            transmute::<Imp, extern "C-unwind" fn(&AnyObject, Sel, NSUInteger) -> isize>(*original)(
                this, sel, options,
            )
        }
    }

    /// A private pasteboard, which this process finds as the general one.
    pub struct OwnClipboard(Retained<AnyObject>);

    impl OwnClipboard {
        pub fn new() -> Self {
            // SAFETY: each replacement has its method's signature, and the
            // pasteboard lives in `self` past every call.
            unsafe {
                let pasteboard: Retained<AnyObject> =
                    msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
                PRIVATE.store(Retained::as_ptr(&pasteboard).cast_mut(), Ordering::Relaxed);
                let general = class!(NSPasteboard)
                    .class_method(sel!(generalPasteboard))
                    .unwrap();
                general.set_implementation(transmute::<
                    extern "C-unwind" fn(&AnyClass, Sel) -> *mut AnyObject,
                    Imp,
                >(private_pasteboard));
                let found: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
                assert_eq!(found.cast_const(), Retained::as_ptr(&pasteboard));

                let method = (pasteboard.class())
                    .instance_method(sel!(prepareForNewContentsWithOptions:))
                    .unwrap();
                PREPARE.set(method.implementation()).unwrap();
                method.set_implementation(transmute::<
                    extern "C-unwind" fn(&AnyObject, Sel, NSUInteger) -> isize,
                    Imp,
                >(prepare));
                Self(pasteboard)
            }
        }

        /// The marker types it carries, and the options it was written with
        /// since the last look.
        fn marks(&self) -> ([bool; 2], Option<NSUInteger>) {
            let carries = [
                c"org.nspasteboard.ConcealedType",
                c"org.nspasteboard.TransientType",
            ]
            // SAFETY: AppKit's own methods on live objects.
            .map(|mark: &CStr| unsafe {
                let mark: Retained<AnyObject> =
                    msg_send![class!(NSString), stringWithUTF8String: mark.as_ptr()];
                let types: Retained<AnyObject> = msg_send![&*self.0, types];
                let carried: Bool = msg_send![&*types, containsObject: &*mark];
                carried.as_bool()
            });
            (carries, OPTIONS.take())
        }

        pub fn assert_marked(&self) {
            assert_eq!(self.marks(), ([true; 2], Some(THIS_MAC_ONLY)));
        }

        pub fn assert_unmarked(&self) {
            assert_eq!(self.marks(), ([false; 2], None));
        }
    }

    impl Drop for OwnClipboard {
        fn drop(&mut self) {
            // SAFETY: no one uses the private pasteboard any more.
            let () = unsafe { msg_send![&*self.0, releaseGlobally] };
        }
    }
}
