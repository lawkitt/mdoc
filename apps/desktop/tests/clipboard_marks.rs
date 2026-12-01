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
        if has("--ignored") {
            return;
        }
        if has("--list") {
            println!("{NAME}: test");
            return;
        }
        // `cargo test <filter>` runs this binary too.
        let (mut filters, mut skips) = (Vec::new(), Vec::new());
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--skip" => skips.extend(args.next().map(String::as_str)),
                arg if !arg.starts_with('-') => filters.push(arg),
                _ => {}
            }
        }
        let named = |names: &[&str]| names.iter().any(|name| NAME.contains(name));
        if (filters.is_empty() || named(&filters)) && !named(&skips) {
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
    use std::ptr::{null, null_mut};
    use windows_sys::{
        Win32::{
            Foundation::{GENERIC_ALL, HGLOBAL, WAIT_ABANDONED, WAIT_OBJECT_0},
            System::{
                DataExchange::{
                    CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
                },
                Memory::{GlobalLock, GlobalSize, GlobalUnlock},
                StationsAndDesktops::{
                    CreateDesktopW, CreateWindowStationW, GetProcessWindowStation,
                    GetUserObjectInformationW, SetProcessWindowStation, SetThreadDesktop, UOI_NAME,
                },
                Threading::{CreateMutexW, WaitForSingleObject},
            },
        },
        core::w,
    };

    /// A non-interactive window station, which has its own clipboard.
    pub struct OwnClipboard;

    impl OwnClipboard {
        pub fn new() -> Self {
            let last = std::io::Error::last_os_error;
            // SAFETY: null names and attributes ask for the defaults, this
            // thread has no windows or hooks yet, and the name's buffer is
            // as long as said.
            unsafe {
                // Windows names an unprivileged process's station after its
                // logon, so a second run beside this one gets the same: one
                // at a time, until the process ends.
                let turn = CreateMutexW(null(), 0, w!("Local\\mdoc-clipboard-marks"));
                assert!(!turn.is_null(), "{}", last());
                let waited = WaitForSingleObject(turn, 60_000);
                assert!(
                    [WAIT_OBJECT_0, WAIT_ABANDONED].contains(&waited),
                    "{waited}"
                );

                let station = CreateWindowStationW(null(), 0, GENERIC_ALL, null());
                assert!(!station.is_null(), "{}", last());
                // The user's clipboard is WinSta0's, the only interactive
                // station. A service may already be in this one; no user
                // reads its clipboard.
                let mut name = [0u16; 64];
                let bytes = size_of_val(&name) as u32;
                let name_at = name.as_mut_ptr().cast();
                let got = GetUserObjectInformationW(station, UOI_NAME, name_at, bytes, null_mut());
                assert_ne!(got, 0, "{}", last());
                let name = String::from_utf16_lossy(&name);
                let name = name.trim_end_matches('\0');
                assert!(
                    !name.is_empty() && !name.eq_ignore_ascii_case("WinSta0"),
                    "{name:?} is the user's"
                );
                assert_ne!(SetProcessWindowStation(station), 0, "{}", last());
                assert_eq!(GetProcessWindowStation(), station);
                let desktop =
                    CreateDesktopW(w!("mdoc-test"), null(), null(), 0, GENERIC_ALL, null());
                assert!(!desktop.is_null(), "{}", last());
                assert_ne!(SetThreadDesktop(desktop), 0, "{}", last());
            }
            Self
        }

        pub fn assert_marked(&self) {
            let [monitors, history, cloud] = marks();
            assert!(monitors.is_some(), "monitors skip it");
            assert_eq!(history, Some(0), "not in Win+V");
            assert_eq!(cloud, Some(0), "not synced");
        }

        pub fn assert_unmarked(&self) {
            assert_eq!(marks(), [None, None, None]);
        }
    }

    /// The clipboard's numbers in the formats Windows reads to leave a copy
    /// out of clipboard monitors, its history and the cloud.
    fn marks() -> [Option<u32>; 3] {
        // SAFETY: the data is read while locked, with the clipboard open,
        // and is at least as long as what is read.
        unsafe {
            assert_ne!(OpenClipboard(null_mut()), 0);
            let data = [
                w!("ExcludeClipboardContentFromMonitorProcessing"),
                w!("CanIncludeInClipboardHistory"),
                w!("CanUploadToCloudClipboard"),
            ]
            .map(|name| {
                let data = GetClipboardData(RegisterClipboardFormatW(name)) as HGLOBAL;
                let number = (!data.is_null()).then(|| GlobalLock(data))?;
                assert!(!number.is_null() && GlobalSize(data) >= size_of::<u32>());
                let value = number.cast::<u32>().read_unaligned();
                GlobalUnlock(data);
                Some(value)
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
        runtime::{AnyClass, AnyObject, Bool, Imp, Method, Sel},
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

    type General = extern "C-unwind" fn(&AnyClass, Sel) -> *mut AnyObject;
    type Prepare = extern "C-unwind" fn(&AnyObject, Sel, NSUInteger) -> isize;
    type Clear = extern "C-unwind" fn(&AnyObject, Sel) -> isize;

    /// `NSPasteboardContentsCurrentHostOnly`: not in Universal Clipboard.
    const THIS_MAC_ONLY: NSUInteger = 1;

    static PRIVATE: AtomicPtr<AnyObject> = AtomicPtr::new(std::ptr::null_mut());
    static PREPARE: OnceLock<Imp> = OnceLock::new();
    static CLEAR: OnceLock<Imp> = OnceLock::new();
    thread_local! {
        /// The options the contents were last prepared with, which no one
        /// can read back; a plain clear has none.
        static OPTIONS: Cell<NSUInteger> = const { Cell::new(0) };
    }

    extern "C-unwind" fn private_pasteboard(_: &AnyClass, _: Sel) -> *mut AnyObject {
        PRIVATE.load(Ordering::Relaxed)
    }

    extern "C-unwind" fn prepare(this: &AnyObject, sel: Sel, options: NSUInteger) -> isize {
        let original = PREPARE.get().expect("set before this is called");
        // SAFETY: the method's own implementation, with its signature.
        let count = unsafe { transmute::<Imp, Prepare>(*original)(this, sel, options) };
        // After the original, which may clear.
        OPTIONS.set(options);
        count
    }

    extern "C-unwind" fn clear(this: &AnyObject, sel: Sel) -> isize {
        let original = CLEAR.get().expect("set before this is called");
        // SAFETY: the method's own implementation, with its signature.
        let count = unsafe { transmute::<Imp, Clear>(*original)(this, sel) };
        OPTIONS.set(0);
        count
    }

    /// A private pasteboard, which this process finds as the general one.
    pub struct OwnClipboard {
        pasteboard: Retained<AnyObject>,
        /// The methods replaced, with their own implementations.
        replaced: [(&'static Method, Imp); 3],
    }

    impl OwnClipboard {
        pub fn new() -> Self {
            // SAFETY: each replacement has its method's signature, and the
            // pasteboard lives in `self` until they are put back.
            unsafe {
                let pasteboard: Retained<AnyObject> =
                    msg_send![class!(NSPasteboard), pasteboardWithUniqueName];
                PRIVATE.store(Retained::as_ptr(&pasteboard).cast_mut(), Ordering::Relaxed);
                let general = class!(NSPasteboard)
                    .class_method(sel!(generalPasteboard))
                    .unwrap();
                let own = pasteboard.class();
                let preparing = own
                    .instance_method(sel!(prepareForNewContentsWithOptions:))
                    .unwrap();
                let clearing = own.instance_method(sel!(clearContents)).unwrap();
                PREPARE.set(preparing.implementation()).unwrap();
                CLEAR.set(clearing.implementation()).unwrap();
                let replaced = [
                    (general, transmute::<General, Imp>(private_pasteboard)),
                    (preparing, transmute::<Prepare, Imp>(prepare)),
                    (clearing, transmute::<Clear, Imp>(clear)),
                ]
                .map(|(method, new)| (method, method.set_implementation(new)));
                let found: *mut AnyObject = msg_send![class!(NSPasteboard), generalPasteboard];
                assert_eq!(found.cast_const(), Retained::as_ptr(&pasteboard));
                Self {
                    pasteboard,
                    replaced,
                }
            }
        }

        /// The marker types it carries, and whether its contents stay on
        /// this Mac.
        fn marks(&self) -> ([bool; 2], bool) {
            let carries = [
                c"org.nspasteboard.ConcealedType",
                c"org.nspasteboard.TransientType",
            ]
            // SAFETY: AppKit's own methods on live objects.
            .map(|mark: &CStr| unsafe {
                let mark: Retained<AnyObject> =
                    msg_send![class!(NSString), stringWithUTF8String: mark.as_ptr()];
                let types: Retained<AnyObject> = msg_send![&*self.pasteboard, types];
                let carried: Bool = msg_send![&*types, containsObject: &*mark];
                carried.as_bool()
            });
            (carries, OPTIONS.get() & THIS_MAC_ONLY != 0)
        }

        pub fn assert_marked(&self) {
            assert_eq!(self.marks(), ([true; 2], true));
        }

        pub fn assert_unmarked(&self) {
            assert_eq!(self.marks(), ([false; 2], false));
        }
    }

    impl Drop for OwnClipboard {
        fn drop(&mut self) {
            // SAFETY: the methods' own implementations, put back before the
            // private pasteboard goes.
            unsafe {
                for (method, original) in self.replaced {
                    method.set_implementation(original);
                }
                let () = msg_send![&*self.pasteboard, releaseGlobally];
            }
        }
    }
}
