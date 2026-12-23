//! ONNX Runtime's telemetry, off in every process that links this crate
//! (#1974).
//!
//! Microsoft's builds have it on by default, and mdoc's are of two kinds:
//!
//! - macOS and Android (since 1.29): an uploader. When the runtime makes its
//!   environment it writes an id and an event store under the user's data
//!   folder and connects to Microsoft.
//! - Windows (NuGet's 1.32.0): no uploader, but trace events in the group
//!   Windows' own diagnostics service collects.
//!
//! Only [`SWITCHES`], read when the environment is made, stop all of it.
//! ort's `with_telemetry(false)` comes after the first event, leaves the
//! uploader running, and Windows can turn the events on again.
use super::SetupError;
use std::ffi::CStr;

/// The runtime's own variables, each `1` before the library loads. The
/// pinned Windows build knows only the second, which Microsoft's tests set
/// and which stops nothing but telemetry. Elsewhere it would hide a first
/// one that stopped working from the check below.
const SWITCHES: &[&CStr] = &[
    c"ORT_DISABLE_TELEMETRY",
    #[cfg(windows)]
    c"ORT_RUNNING_UNIT_TESTS",
];

/// Runs [`switch_off`] before `main`, so the app, its workers, the examples,
/// the tests and the iOS core need no call of their own, and no thread that
/// reads the environment runs yet. Not on Android, where the core is loaded
/// into a running app: there the app has to set [`SWITCHES`] before it loads
/// the runtime, or [`require_off`] refuses.
#[cfg(not(target_os = "android"))]
#[allow(unsafe_code)]
// Startup function table (#897).
// SAFETY: each section is its platform's table of functions called once at
// startup, their result ignored; `switch_off` has that signature.
#[cfg_attr(
    target_vendor = "apple",
    unsafe(link_section = "__DATA,__mod_init_func,mod_init_funcs")
)]
#[cfg_attr(windows, unsafe(link_section = ".CRT$XCU"))]
#[cfg_attr(target_os = "linux", unsafe(link_section = ".init_array"))]
#[used]
static BEFORE_MAIN: extern "C" fn() = switch_off;

/// Through the OS: Rust's std promises nothing before `main`.
#[cfg(all(unix, not(target_os = "android")))]
#[allow(unsafe_code)] // setenv (#897).
extern "C" fn switch_off() {
    use std::ffi::{c_char, c_int};
    unsafe extern "C" {
        fn setenv(name: *const c_char, value: *const c_char, overwrite: c_int) -> c_int;
    }
    for name in SWITCHES {
        // SAFETY: both strings are NUL-terminated and setenv copies them;
        // `main` has not started, so no other thread uses the environment.
        unsafe { setenv(name.as_ptr(), c"1".as_ptr(), 1) };
    }
}

#[cfg(windows)]
#[allow(unsafe_code)] // SetEnvironmentVariableA (#897).
extern "C" fn switch_off() {
    use windows_sys::Win32::System::Environment::SetEnvironmentVariableA;
    for name in SWITCHES {
        // SAFETY: both strings are NUL-terminated and copied; Windows guards
        // the environment with its own lock.
        unsafe { SetEnvironmentVariableA(name.as_ptr().cast(), c"1".as_ptr().cast()) };
    }
}

/// Refuses to go on while the runtime could send. A process that missed the
/// switch then fails at its first scan instead of sending in silence.
pub(super) fn require_off() -> Result<(), SetupError> {
    // Whatever links the loader links the table entry with it.
    #[cfg(not(target_os = "android"))]
    std::hint::black_box(&BEFORE_MAIN);
    let off = |name: &CStr| {
        (name.to_str().ok().and_then(std::env::var_os)).is_some_and(|value| value == "1")
    };
    if SWITCHES.iter().copied().all(off) {
        Ok(())
    } else {
        Err(SetupError::TelemetryOn)
    }
}

/// Run by the OCR smoke test, so before every release and by each PR that
/// moves the runtime's pin. An update that renames a switch, moves the store
/// or adds another way to send fails here.
#[cfg(all(
    test,
    any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )
))]
pub(super) mod check {
    #[cfg(target_os = "macos")]
    use super::{SWITCHES, SetupError};
    use crate::ocr::validate;
    #[cfg(target_os = "macos")]
    use crate::ocr::{load_onnx_runtime, onnx_runtime_path};
    use std::{
        path::{Path, PathBuf},
        process::{Child, Command, Stdio},
    };

    const ROOT: &str = "MDOC_TELEMETRY_CHECK_OCR";
    const DONE: &str = "the import ended with telemetry off";
    /// Leaves the runtime's telemetry on: macOS only, where the sandbox
    /// denies the network.
    #[cfg(target_os = "macos")]
    const ON: &str = "MDOC_TELEMETRY_CHECK_ON";
    /// An attempt came within 4 s of the start with telemetry on.
    #[cfg(target_os = "macos")]
    const WAIT: std::time::Duration = std::time::Duration::from_secs(20);

    /// An OCR import with the pinned runtime under `root` sends nothing and
    /// leaves nothing behind.
    pub fn sends_nothing(root: &Path) {
        let quiet = Run::start(root, &[]);
        // The same check with telemetry on must fail, or it proves nothing.
        #[cfg(target_os = "macos")]
        let control = Run::start(root, &[(ON, "1")]);

        let (status, output, files) = quiet.finish();
        assert!(
            status.success() && output.contains(DONE),
            "the runtime tried to send, or the import failed ({status}):\n{output}"
        );
        assert_eq!(files, Vec::<PathBuf>::new(), "the runtime kept a store");

        #[cfg(target_os = "macos")]
        {
            use std::os::unix::process::ExitStatusExt;
            let (status, output, files) = control.finish();
            assert_eq!(
                status.signal(),
                Some(9),
                "with telemetry on, no attempt was caught ({status}):\n{output}"
            );
            assert!(!files.is_empty(), "with telemetry on, no store was seen");
        }
    }

    struct Run {
        child: Child,
        home: tempfile::TempDir,
    }
    impl Run {
        /// This test binary again, as a process with an empty home folder and
        /// a bare environment: the runtime is silent by itself wherever it
        /// sees a CI service's variables, and the switches must come from the
        /// process, not from here.
        fn start(root: &Path, extra: &[(&str, &str)]) -> Self {
            let home = tempfile::tempdir().unwrap();
            let test = std::env::current_exe().unwrap();
            // One network call kills the process. It covers what the system
            // would do on the process's behalf: name lookups and transfers.
            #[cfg(target_os = "macos")]
            let mut command = {
                let mut command = Command::new("/usr/bin/sandbox-exec");
                command.args([
                    "-p",
                    r#"(version 1)(allow default)(deny network* (with send-signal SIGKILL))(deny mach-lookup (global-name "com.apple.dnssd.service") (global-name-regex #"^com\.apple\.nsurlsessiond") (with send-signal SIGKILL))"#,
                ]);
                command.arg(test);
                command
            };
            #[cfg(windows)]
            let mut command = Command::new(test);
            command
                .args(["ocr::telemetry::check::import_in_child", "--exact"])
                .args(["--ignored", "--nocapture", "--test-threads=1"])
                .env_clear()
                .envs(
                    [
                        "PATH",
                        "SystemRoot",
                        "SystemDrive",
                        "windir",
                        "TMPDIR",
                        "TEMP",
                        "TMP",
                    ]
                    .into_iter()
                    .filter_map(|name| Some((name, std::env::var_os(name)?))),
                )
                .envs(["HOME", "USERPROFILE", "LOCALAPPDATA", "APPDATA"].map(|v| (v, home.path())))
                .env(ROOT, root)
                // OCR's PDF reader wants a cache folder, which Windows does
                // not find under the empty home; nothing is written there.
                .env("PDF_INSPECTOR_MODEL_CACHE", root)
                .envs(extra.iter().copied())
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
            Self {
                child: command.spawn().unwrap(),
                home,
            }
        }

        fn finish(self) -> (std::process::ExitStatus, String, Vec<PathBuf>) {
            let output = self.child.wait_with_output().unwrap();
            let text = [output.stdout, output.stderr]
                .map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            let mut files = Vec::new();
            let mut folders = vec![self.home.path().to_path_buf()];
            while let Some(folder) = folders.pop() {
                for entry in std::fs::read_dir(folder).unwrap() {
                    let entry = entry.unwrap();
                    if entry.file_type().unwrap().is_dir() {
                        folders.push(entry.path());
                    } else {
                        files.push(entry.path());
                    }
                }
            }
            (output.status, text.join("\n"), files)
        }
    }

    #[test]
    #[ignore = "run by setup_and_offline_english_russian_smoke"]
    fn import_in_child() {
        let Some(root) = std::env::var_os(ROOT).map(PathBuf::from) else {
            return;
        };
        #[cfg(target_os = "macos")]
        if std::env::var_os(ON).is_some() {
            return load_with_telemetry_on(&onnx_runtime_path(&root));
        }
        let installed = validate(&root).unwrap();
        let pdf = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/ocr-qualification/english.pdf");
        crate::import::prepare(&pdf, Some(&installed), false).unwrap();
        #[cfg(target_os = "macos")]
        std::thread::sleep(WAIT);
        #[cfg(windows)]
        no_telemetry_provider();
        println!("{DONE}");
    }

    /// What a process that forgot the switch, and got past the refusal, does.
    #[cfg(target_os = "macos")]
    #[allow(unsafe_code)] // remove_var (#897).
    fn load_with_telemetry_on(runtime: &Path) {
        for name in SWITCHES {
            // SAFETY: the one test of this process; nothing else runs that
            // uses the environment.
            unsafe { std::env::remove_var(name.to_str().unwrap()) };
        }
        assert!(matches!(
            load_onnx_runtime(runtime),
            Err(SetupError::TelemetryOn)
        ));
        ort::init_from(runtime).unwrap().commit();
        let _session = ort::session::Session::builder().unwrap();
        std::thread::sleep(WAIT);
    }

    /// Windows: the events go to the system, not the network, so the check is
    /// that the runtime never registered as their source. Its local log
    /// provider, in no telemetry group, shows that the list is right.
    #[cfg(windows)]
    fn no_telemetry_provider() {
        const TELEMETRY: &str = "3A26B1FF-7484-7484-7484-15261F42614D";
        const LOCAL_LOG: &str = "929DD115-1ECB-4CB5-B060-EBD4983C421D";
        let output = Command::new("logman")
            .args([
                "query",
                "providers",
                "-pid",
                &std::process::id().to_string(),
            ])
            .output()
            .unwrap();
        let list = String::from_utf8_lossy(&output.stdout).to_uppercase();
        assert!(list.contains(LOCAL_LOG), "not the runtime's list:\n{list}");
        assert!(
            !list.contains(TELEMETRY),
            "telemetry is registered:\n{list}"
        );
    }
}
