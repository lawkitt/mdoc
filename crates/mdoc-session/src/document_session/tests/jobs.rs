//! Imports and scans as jobs: what stops one, and what an import leaves out.
use super::*;
use std::path::Path;

/// The OCR pages a resuming import keeps, in a folder the test names.
fn kept_folder(scratch: &Scratch) -> String {
    scratch.path().join("ocr").display().to_string()
}

/// Cancelling from the progress callback, or starting a newer import
/// there, leaves the import out: the current document stays.
#[test]
fn a_cancelled_or_superseded_import_never_replaces_the_document() {
    struct Then(Arc<DocumentSession>, bool);
    impl JobProgress for Then {
        fn stage(&self, _: JobStage) {
            if self.1 {
                self.0.cancel();
            } else {
                self.0.import_text("Newer".into(), "Newer".into()).unwrap();
            }
        }
        fn advanced(&self, _: u64, _: u64) {}
        fn remaining(&self, _: u64) {}
        fn thermal(&self) -> Thermal {
            Thermal::Nominal
        }
        fn free_memory(&self) -> Option<u64> {
            None
        }
    }
    let scratch = Scratch::new();
    let path = scratch.path().join("old.md");
    std::fs::write(&path, "Older").unwrap();
    let phone = Phone::new();
    let session = phone.read("Current");
    for cancel in [true, false] {
        let result = session.import_file(
            path.display().to_string(),
            ImportOptions::default(),
            Some(Box::new(Then(session.clone(), cancel))),
        );
        assert!(matches!(result, Err(CoreError::Cancelled)), "{result:?}");
    }
    assert_eq!(session.snapshot().unwrap().text, "Newer");
    // A cancel during that job stopped it, and only it.
    let next = session.import_file(path.display().to_string(), ImportOptions::default(), None);
    assert_eq!(next.unwrap().text, "Older");
}

/// #680: a cancel for the job about to start stops it, for an import
/// and for a scan; the job after it runs.
#[test]
fn a_cancel_just_before_a_job_stops_it() {
    let scratch = Scratch::new();
    let path = scratch.path().join("old.md");
    std::fs::write(&path, "Ann Lee, ann@example.com.").unwrap();
    let import = |session: &DocumentSession| {
        session.import_file(path.display().to_string(), ImportOptions::default(), None)
    };
    let phone = Phone::new();
    let session = phone.read("Current");
    session.cancel_job(session.next_job());
    let result = import(&session);
    assert!(matches!(result, Err(CoreError::Cancelled)), "{result:?}");
    assert_eq!(session.snapshot().unwrap().text, "Current");
    import(&session).unwrap();
    session.cancel_job(session.next_job());
    let result = session.scan(None, None);
    assert!(matches!(result, Err(CoreError::Cancelled)), "{result:?}");
    assert!(session.snapshot().unwrap().mentions.is_empty());
    assert_eq!(session.scan(None, None).unwrap().mentions.len(), 1);
}

/// A job blocked in its progress callback, until released.
struct Blocked {
    entered: Mutex<Option<std::sync::mpsc::Sender<()>>>,
    release: Mutex<std::sync::mpsc::Receiver<()>>,
}

impl JobProgress for Blocked {
    fn stage(&self, _: JobStage) {
        if let Some(entered) = self.entered.lock().unwrap().take() {
            entered.send(()).unwrap();
            self.release.lock().unwrap().recv().unwrap();
        }
    }
    fn advanced(&self, _: u64, _: u64) {}
    fn remaining(&self, _: u64) {}
    fn thermal(&self) -> Thermal {
        Thermal::Nominal
    }
    fn free_memory(&self) -> Option<u64> {
        None
    }
}

/// What the platforms call from their main thread returns at once
/// while a job runs: Android cancels from it, and a blocked main thread
/// misses the system's deadlines.
#[test]
fn main_thread_calls_never_wait_for_a_running_job() {
    use std::{
        sync::mpsc,
        time::{Duration, Instant},
    };
    let scratch = Scratch::new();
    let path = scratch.path().join("old.md");
    std::fs::write(&path, "Ann Lee wrote.").unwrap();
    let phone = Phone::new();
    let session = phone.read("Current");
    let (entered, on_enter) = mpsc::channel();
    let (release, on_release) = mpsc::channel();
    let progress = Blocked {
        entered: Mutex::new(Some(entered)),
        release: Mutex::new(on_release),
    };
    let job = {
        let session = session.clone();
        let path = path.display().to_string();
        std::thread::spawn(move || {
            session.import_file(path, ImportOptions::default(), Some(Box::new(progress)))
        })
    };
    on_enter.recv_timeout(Duration::from_secs(10)).unwrap();
    let began = Instant::now();
    session.cancel();
    let next = session.next_job();
    session.cancel_job(next - 1);
    assert_eq!(session.snapshot().unwrap().text, "Current");
    assert_eq!(session.info().unwrap().title, "Letter");
    let took = began.elapsed();
    assert!(took < Duration::from_millis(500), "{took:?}");
    release.send(()).unwrap();
    let result = job.join().unwrap();
    assert!(matches!(result, Err(CoreError::Cancelled)), "{result:?}");
    assert_eq!(session.snapshot().unwrap().text, "Current");
}

/// A cancel for a job that ended, as one may while the app saves, never stops the next job.
#[test]
fn a_cancel_after_a_job_ended_leaves_the_next_one() {
    let session = Phone::new().session();
    let job = session.next_job();
    session
        .import_text("Ann Lee, ann@example.com.".into(), "Letter".into())
        .unwrap();
    session.cancel_job(job);
    session.cancel();
    assert_eq!(session.scan(None, None).unwrap().mentions.len(), 1);
    // A ticket for a job two ahead is no ticket.
    session.cancel_job(session.next_job() + 1);
    session.scan(None, None).unwrap();
}

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures")
        .join(name)
        .display()
        .to_string()
}

/// Comments are context for the original, never part of the document:
/// no comment's text or author (an annotation's, for a PDF) reaches the
/// text, Copy for AI, Share or the saved file.
#[test]
fn comments_never_reach_the_saved_copied_or_shared_text() {
    let phone = Phone::new();
    let vault = &phone.vault;
    for name in [
        "import/handmade-comments.docx",
        "import/handmade-comments.odt",
        "import/handmade-comments.rtf",
        "import/text_annotations.pdf",
    ] {
        let path = fixture(name);
        let source = mdoc_import::import::Source::read(Path::new(&path)).unwrap();
        let comments: Vec<_> = mdoc_import::import::source_comments(&source)
            .into_iter()
            .chain(
                mdoc_import::import::source_annotations(&source, None)
                    .unwrap_or_default()
                    .iter()
                    .enumerate()
                    .map(|(i, a)| mdoc_import::comments::Comment::from_pdf(i, a)),
            )
            .collect();
        assert!(comments.len() >= 6, "{name}");
        let session = phone.session();
        let snapshot = session
            .import_file(path, ImportOptions::default(), None)
            .unwrap();
        session.scan(None, None).unwrap();
        session.review(ReviewAction::ReplaceAll).unwrap();
        let saved = session.save_into_vault().unwrap();
        let carried = [
            snapshot.text,
            session.hand_off().unwrap().text,
            vault.store().document(&saved.id).unwrap().markdown,
        ];
        for comment in &comments {
            for words in [comment.text.trim(), comment.author.trim()] {
                if words.is_empty() {
                    continue;
                }
                for text in &carried {
                    assert!(!text.contains(words), "{name}: {words:?} was carried");
                }
            }
        }
    }
}

/// Every file under `root`, sorted.
fn files(root: &Path) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(files(&path));
        } else {
            found.push(path);
        }
    }
    found.sort();
    found
}

/// The encrypted PDF fixtures' user password, a published test value.
const PDF_PASSWORD: &str = "Petrov-2026";

/// A locked PDF on the phones (#1024 item 11), AES-128 and AES-256: no
/// password asks for one, a wrong one asks again, and the right one
/// gives what its open twin gives. Encryption no password opens says so
/// whatever is typed, and a PDF locked only against editing opens with
/// none. Nothing is written beside it or into the app's OCR folder: no
/// kept pages, no unlocked copy.
#[test]
fn a_locked_pdf_imports_with_its_password_only() {
    let scratch = Scratch::new();
    let copy = |name: &str| {
        let path = scratch.path().join(name);
        std::fs::copy(fixture(&format!("pdf-source/{name}")), &path).unwrap();
        path.display().to_string()
    };
    let import = |path: &str, password: Option<&str>| {
        Phone::new().session().import_file_resuming(
            kept_folder(&scratch),
            path.into(),
            ImportOptions {
                password: password.map(Into::into),
                ..ImportOptions::default()
            },
            None,
        )
    };
    let open = Phone::new()
        .session()
        .import_file(
            fixture("pdf-source/comments.pdf"),
            ImportOptions::default(),
            None,
        )
        .unwrap();
    // The AES-256 copy with its standard security handler swapped for
    // one no reader knows, the same length so every offset still holds.
    let unknown = scratch.path().join("unknown-handler.pdf");
    let mut bytes = std::fs::read(fixture("pdf-source/comments-aes256.pdf")).unwrap();
    let at = bytes
        .windows(b"/Standard".len())
        .position(|window| window == b"/Standard")
        .unwrap();
    bytes[at..at + b"/Nonstand".len()].copy_from_slice(b"/Nonstand");
    std::fs::write(&unknown, bytes).unwrap();
    let unknown = unknown.display().to_string();
    let locked = ["comments-aes128.pdf", "comments-aes256.pdf"].map(copy);
    let owner_only = copy("comments-owner-only.pdf");
    let before = files(scratch.path());
    for path in &locked {
        assert!(
            matches!(import(path, None), Err(CoreError::NeedsPassword)),
            "{path}"
        );
        assert!(
            matches!(
                import(path, Some("petrov-2026")),
                Err(CoreError::WrongPassword)
            ),
            "{path}"
        );
        let unlocked = import(path, Some(PDF_PASSWORD)).unwrap();
        assert_eq!(unlocked.text, open.text, "{path}");
        assert_eq!(unlocked.warning, open.warning, "{path}");
        assert_eq!(unlocked.left_out, open.left_out, "{path}");
    }
    for password in [None, Some(PDF_PASSWORD), Some("wrong")] {
        match import(&unknown, password) {
            Err(CoreError::Import { message }) => assert_eq!(
                message,
                "This PDF uses encryption mdoc can’t open. Import an unlocked copy."
            ),
            other => panic!("{password:?}: {:?}", other.map(|_| ())),
        }
    }
    let owner_only = import(&owner_only, None).unwrap();
    assert_eq!(owner_only.text, open.text);
    assert_eq!(owner_only.left_out, open.left_out);
    assert_eq!(files(scratch.path()), before);
}

/// With the OCR runtime: a locked, partly scanned PDF recognized through
/// the phones' resumable import keeps no page (#1024 decision 7). A
/// cancelled run leaves nothing to resume, and the next one, with its
/// password, gives its open twin's document.
#[test]
#[ignore = "downloads OCR runtimes/models; requires Apple Silicon macOS or Windows x64"]
#[cfg(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "windows", target_arch = "x86_64")
))]
fn a_locked_scan_keeps_no_pages_on_the_phones() {
    struct CancelAtFirstPage(Arc<DocumentSession>);
    impl JobProgress for CancelAtFirstPage {
        fn stage(&self, _: JobStage) {}
        fn advanced(&self, _: u64, _: u64) {
            self.0.cancel();
        }
        fn remaining(&self, _: u64) {}
        fn thermal(&self) -> Thermal {
            Thermal::Nominal
        }
        fn free_memory(&self) -> Option<u64> {
            None
        }
    }
    let scratch = Scratch::new();
    let models = scratch.path().join("models");
    let installed = mdoc_import::ocr::install_config_in(
        &models,
        &mdoc_store::settings::OcrConfig {
            model: mdoc_store::settings::OcrModel::Cyrillic,
            ..Default::default()
        },
        &mdoc_import::model_download::Progress::default(),
    )
    .unwrap();
    let ocr = OcrPaths {
        root: models.display().to_string(),
        model: crate::setup::ModelId::OcrEnglishRussian,
        pdfium: installed.pdfium.display().to_string(),
        onnx: installed.onnx.display().to_string(),
    };
    let options = |password: Option<&str>| ImportOptions {
        ocr: Some(ocr.clone()),
        password: password.map(Into::into),
        ..ImportOptions::default()
    };
    let locked = fixture("pdf-source/partly-scanned-aes256.pdf");
    let session = Phone::new().session();
    let stopped = session.import_file_resuming(
        kept_folder(&scratch),
        locked.clone(),
        options(Some(PDF_PASSWORD)),
        Some(Box::new(CancelAtFirstPage(session.clone()))),
    );
    assert!(
        matches!(stopped, Err(CoreError::Cancelled)),
        "{:?}",
        stopped.map(|_| ())
    );
    let imports = Path::new(&kept_folder(&scratch)).to_owned();
    assert!(!imports.exists(), "nothing kept");
    let recognized = Phone::new()
        .session()
        .import_file_resuming(
            kept_folder(&scratch),
            locked,
            options(Some(PDF_PASSWORD)),
            None,
        )
        .unwrap();
    let open = Phone::new()
        .session()
        .import_file(
            fixture("import/handmade-partly-scanned.pdf"),
            options(None),
            None,
        )
        .unwrap();
    assert_eq!(recognized.text, open.text);
    assert!(!imports.exists(), "nothing kept");
}

/// Import options never show their password.
#[test]
fn import_options_never_show_the_password() {
    let options = ImportOptions {
        password: Some("Petrov-2026".into()),
        ..ImportOptions::default()
    };
    let shown = format!("{options:?} {options:#?}");
    assert!(!shown.contains("Petrov"), "{shown}");
}
