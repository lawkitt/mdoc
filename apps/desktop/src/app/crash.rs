//! Local crash reports the user may preview and send. A panic hook
//! writes one masked report; the next launch offers it. Nothing is sent
//! automatically: Send opens a prefilled GitHub issue in the browser.
use super::text::{self, compose};
use mdoc_store::crash::mask;
use std::path::PathBuf;

const ISSUES: &str = "https://github.com/lawkitt/mdoc/issues/new";
/// Room left for the report in an issue URL; browsers and GitHub cut longer ones.
const URL_BODY_LIMIT: usize = 6000;

pub fn report_path() -> Option<PathBuf> {
    mdoc_store::app_paths::data_local_dir().map(|dir| dir.join("mdoc/crash-report.txt"))
}

/// The program file's modification time at launch: a different one at panic
/// time means the binary was rebuilt or updated underneath the running app,
/// and backtrace symbols (read from the file then) are unreliable.
static LAUNCH_MTIME: std::sync::OnceLock<Option<std::time::SystemTime>> =
    std::sync::OnceLock::new();
/// What the window showed last, in words and numbers only (no text).
static UI_STATE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn exe_mtime() -> Option<std::time::SystemTime> {
    std::env::current_exe()
        .ok()
        .and_then(|exe| std::fs::metadata(exe).ok())
        .and_then(|meta| meta.modified().ok())
}

/// Record the window's state for the next report, e.g. "document · panel open".
/// Callers pass words and numbers only, never document text or names.
pub fn note_state(state: String) {
    if let Ok(mut current) = UI_STATE.lock()
        && *current != state
    {
        *current = state;
    }
}

/// Write a masked report on panic, then run the default hook so the process
/// ends as before. Only the most recent report is kept.
pub fn install() {
    LAUNCH_MTIME.get_or_init(exe_mtime);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Some(path) = report_path() {
            let location = info
                .location()
                .map(|l| format!("{}:{}:{}", l.file(), l.line(), l.column()))
                .unwrap_or_default();
            let message = info
                .payload()
                .downcast_ref::<&str>()
                .map(|s| s.to_string())
                .or_else(|| info.payload().downcast_ref::<String>().cloned())
                .unwrap_or_else(|| text::NO_MESSAGE.into());
            let thread = std::thread::current();
            let backtrace = std::backtrace::Backtrace::force_capture().to_string();
            let mut report = compose(
                &message,
                &location,
                thread.name().unwrap_or("unnamed"),
                &backtrace,
            );
            let context = context(
                &backtrace,
                LAUNCH_MTIME.get().copied().flatten() != exe_mtime(),
                UI_STATE.lock().map(|s| s.clone()).unwrap_or_default(),
            );
            if !context.is_empty() {
                // Context goes before the long backtrace so it survives the URL cut.
                if let Some(at) = report.find(text::BACKTRACE) {
                    report.insert_str(at, &format!("\n\n{context}"));
                }
            }
            if let Some(dir) = path.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(&path, mask(&report, dirs::home_dir().as_deref()));
        }
        previous(info);
    }));
}

/// Keep this process, and the workers it starts, out of Windows Error
/// Reporting: a crash would otherwise be archived under ProgramData and
/// uploaded to Microsoft, and the process holds document text. Called first in
/// `main`, so it covers the app and every worker mode. Microsoft documents
/// SEM_NOGPFAULTERRORBOX as "the system does not invoke Windows Error
/// Reporting"; it also holds for fast-fail aborts (a release panic, an
/// allocation failure), which skip in-process handlers. Children inherit the
/// error mode; nothing is written outside the process.
#[cfg(windows)]
#[allow(unsafe_code)] // SetErrorMode (#897).
pub fn keep_out_of_windows_error_reporting() {
    use windows_sys::Win32::System::Diagnostics::Debug::{
        GetErrorMode, SEM_NOGPFAULTERRORBOX, SetErrorMode,
    };
    // SAFETY: no pointers; it only changes this process's error-mode flags,
    // keeping the ones already set.
    unsafe {
        SetErrorMode(GetErrorMode() | SEM_NOGPFAULTERRORBOX);
    }
}

/// This process's error mode, for the test that keeps the call above in place.
#[cfg(all(windows, debug_assertions))]
#[allow(unsafe_code)] // GetErrorMode (#897).
pub fn error_mode() -> u32 {
    // SAFETY: no pointers; it only reads this process's error-mode flags.
    unsafe { windows_sys::Win32::System::Diagnostics::Debug::GetErrorMode() }
}

/// Lines that place a crash: the first frame in mdoc's own code, whether the
/// program changed since launch, and what the window showed.
fn context(backtrace: &str, rebuilt: bool, state: String) -> String {
    let mut lines = Vec::new();
    if let Some(frame) = first_own_frame(backtrace) {
        lines.push(text::first_frame(frame));
    }
    if rebuilt {
        lines.push(text::REBUILT.to_string());
    }
    if !state.is_empty() {
        lines.push(text::window_state(state));
    }
    lines.join("\n")
}

/// The innermost backtrace frame in mdoc's workspace: its function and its
/// workspace-relative source line, e.g. `mdoc_editor::tables::shape_cell_lines
/// at crates/mdoc-editor/src/tables.rs:1290:21`.
fn first_own_frame(backtrace: &str) -> Option<String> {
    let root = workspace_root();
    let mut lines = backtrace.lines().peekable();
    while let Some(line) = lines.next() {
        // "  12: crate::module::function" then "             at path:line:col".
        let Some((_, function)) = line.trim_start().split_once(": ") else {
            continue;
        };
        // Capturing inside the panic hook puts its closure before the panic's
        // callers. It reports the failure; it is not the failing frame.
        if function.starts_with("mdoc::app::crash::install::") {
            continue;
        }
        let Some(at) = lines
            .peek()
            .and_then(|l| l.trim_start().strip_prefix("at "))
        else {
            continue;
        };
        let relative = at
            .strip_prefix(root)
            .map(|p| p.trim_start_matches('/'))
            .or_else(|| at.strip_prefix("./"))
            .map(|p| p.strip_prefix("apps/desktop/").unwrap_or(p));
        if let Some(relative) =
            relative.filter(|p| p.starts_with("src/") || p.starts_with("crates/"))
        {
            return Some(text::frame(function, relative));
        }
    }
    None
}

/// The workspace's root, which holds the app at `apps/desktop`.
fn workspace_root() -> &'static str {
    let manifest = env!("CARGO_MANIFEST_DIR");
    (manifest.strip_suffix("/apps/desktop"))
        .or_else(|| manifest.strip_suffix("\\apps\\desktop"))
        .unwrap_or(manifest)
}

/// The pending report, masked again in case an older build wrote it.
pub fn pending() -> Option<String> {
    let text = std::fs::read_to_string(report_path()?).ok()?;
    let text = text.trim();
    (!text.is_empty()).then(|| mask(text, dirs::home_dir().as_deref()))
}

pub fn discard() {
    // Tests never touch the real app data.
    if cfg!(test) {
        return;
    }
    if let Some(path) = report_path() {
        let _ = std::fs::remove_file(path);
    }
}

/// A new GitHub issue prefilled with the report, cut to fit a URL.
pub fn issue_url(report: &str) -> String {
    let mut body = report.to_string();
    if body.len() > URL_BODY_LIMIT {
        let mut cut = URL_BODY_LIMIT;
        while !body.is_char_boundary(cut) {
            cut -= 1;
        }
        body.truncate(cut);
        body.push_str(text::CUT);
    }
    let body = text::issue_body(body);
    url::Url::parse_with_params(
        ISSUES,
        [("title", text::CRASH_REPORT), ("body", body.as_str())],
    )
    .map(String::from)
    .unwrap_or_else(|_| ISSUES.into())
}
