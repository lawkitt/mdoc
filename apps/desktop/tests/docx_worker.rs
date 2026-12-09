// A locked DOCX rendered by the shipping worker and in process leaves
// nothing on disk (#1024).
use mdoc_import::{
    docx_preview::{DocxPreview, LinkMark, render_in_process, render_with_executable},
    import::{Password, SharedBytes, Source},
};
use std::{
    path::Path,
    sync::{Arc, atomic::AtomicBool},
    time::Duration,
};

/// The PDF a preview drew, parsed from its bytes.
fn parsed(preview: &DocxPreview) -> Arc<gpui_pdf::Document> {
    gpui_pdf::parse(gpui_pdf::PdfData::from(Arc::new(preview.pdf.clone()))).unwrap()
}

/// The app's comment-mark reader (`document::preview::read_comment_marks`), for the
/// renders in process.
fn marks(pdf: &SharedBytes) -> Result<Vec<LinkMark>, String> {
    let doc = gpui_pdf::parse(gpui_pdf::PdfData::from(Arc::new(pdf.clone())))
        .map_err(|e| format!("{e:?}"))?;
    Ok(gpui_pdf::link_marks(&doc)
        .into_iter()
        .map(|m| LinkMark {
            page: m.page,
            rect: mdoc_import::docx_preview::AnchorRect {
                x: m.x,
                y: m.y,
                w: m.w,
                h: m.h,
            },
            target: m.target,
        })
        .collect())
}

/// The password of every locked fixture (`tests/fixtures/locked-office`).
const FIXTURE_PASSWORD: &str = "Petrov-2026";

/// Seam 2's no-disk test (#1024): with the temporary folder pointed at an
/// empty directory, rendering a locked DOCX, unlocked in memory, leaves it
/// empty, in the worker and in process alike. The test runs itself again as
/// a child process whose temporary folder is that directory, so the worker
/// it starts inherits it too.
#[test]
fn rendering_a_locked_docx_writes_nothing_to_the_temporary_folder() {
    const CHILD: &str = "MDOC_NO_DISK_CHILD";
    if std::env::var_os(CHILD).is_some() {
        render_locked_documents();
        return;
    }
    let temporary = tempfile::tempdir().unwrap();
    let empty = temporary.path().join("empty");
    std::fs::create_dir(&empty).unwrap();
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "rendering_a_locked_docx_writes_nothing_to_the_temporary_folder",
            "--exact",
            "--nocapture",
        ])
        .env(CHILD, "1")
        .env("TMPDIR", &empty)
        .env("TMP", &empty)
        .env("TEMP", &empty)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    // The child ran the renders, not a filtered-out nothing.
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("rendered 4 locked documents"),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let left: Vec<_> = std::fs::read_dir(&empty)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(left.is_empty(), "left in the temporary folder: {left:?}");
}

/// The child half: Word's own locked DOCX, and the comments fixture locked
/// here so the marks are read from the PDF too, each rendered by the worker
/// and in process.
fn render_locked_documents() {
    assert_eq!(
        std::env::temp_dir(),
        Path::new(&std::env::var_os("TMPDIR").unwrap())
    );
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures");
    let comments = std::fs::read(fixtures.join("docx-preview/comments.docx")).unwrap();
    let locked_comments =
        craft_offcrypto::encrypt_with_spin_count(&comments, FIXTURE_PASSWORD, 1000).unwrap();
    let word = std::fs::read(fixtures.join("locked-office/word-locked.docx")).unwrap();
    let mut rendered = 0;
    for (name, locked, text) in [
        ("Locked comments.docx", locked_comments, "First"),
        ("Engagement letter.docx", word, "Engagement letter"),
    ] {
        let source = Source::new(name.into(), None, locked)
            .unlock(Some(&Password::new(FIXTURE_PASSWORD.into())))
            .unwrap();
        assert!(source.unlocked(), "{name}");
        for preview in [
            render_with_executable(
                &source,
                Arc::new(AtomicBool::new(false)),
                Path::new(env!("CARGO_BIN_EXE_mdoc")),
                Duration::from_secs(30),
                Default::default(),
                None,
            )
            .unwrap(),
            render_in_process(
                &source,
                Arc::new(AtomicBool::new(false)),
                marks,
                Default::default(),
                None,
            )
            .unwrap(),
        ] {
            if name == "Locked comments.docx" {
                assert!(!preview.anchors.is_empty(), "the marks were read");
            }
            let pdf = parsed(&preview);
            assert!(
                gpui_pdf::extract_page_text(&pdf, 0)
                    .unwrap()
                    .text()
                    .contains(text),
                "{name}"
            );
            rendered += 1;
        }
    }
    println!("rendered {rendered} locked documents");
}

/// The worker renders the bytes it is given and the cards read them too:
/// no file needs to exist for either.
#[test]
fn worker_renders_held_bytes_without_their_file() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/docx-preview/comments.docx");
    let held = Source::new(
        Path::new("never-written.docx").into(),
        None,
        std::fs::read(&path).unwrap(),
    );
    let preview = render_with_executable(
        &held,
        Arc::new(AtomicBool::new(false)),
        Path::new(env!("CARGO_BIN_EXE_mdoc")),
        Duration::from_secs(30),
        Default::default(),
        None,
    )
    .unwrap();
    assert_eq!(preview.comments.len(), 6);
    let pdf = parsed(&preview);
    assert!(
        gpui_pdf::extract_page_text(&pdf, 0)
            .unwrap()
            .text()
            .contains("First")
    );
}
