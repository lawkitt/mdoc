//! A DOCX file's Original on iOS. The core draws it in memory, and the
//! platform reads the PDF's comment marks with PDFKit on the render thread.
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Mutex, atomic::AtomicBool},
};

use mdoc_import::{
    docx_preview::{self, AnchorRect, DocxPreview, LinkMark, PreviewError, RenderOptions},
    import::{Password, Source},
};

use crate::CoreError;

/// Reads the rendered PDF's comment marks: its `/Link` annotations whose
/// URI starts with `mdoc-comment:`. Called on the render's thread.
#[uniffi::export(callback_interface)]
pub trait CommentMarkReader: Send + Sync {
    fn comment_marks(&self, pdf: Vec<u8>) -> Vec<CommentMark>;
}

/// One comment mark: a `/Link` rectangle and its URI after the scheme.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CommentMark {
    /// 0-based page index.
    pub page: u32,
    pub rect: PageRect,
    pub target: String,
}

/// A rectangle in normalized page coordinates: 0..1 of the page's width and
/// height, top-left origin.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct PageRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// A comment of the source document, as written: never scanned.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct OriginalComment {
    pub id: String,
    pub author: String,
    pub date: String,
    pub text: String,
    /// The commented passage's text.
    pub quote: String,
    /// The `id` of the comment this one replies to, if any.
    pub parent: Option<String>,
    /// The thread was marked done in Word.
    pub resolved: bool,
}

/// Where a comment sits on one rendered page, in document order.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CommentAnchor {
    /// The comment's `OriginalComment::id`.
    pub id: String,
    /// 0-based page index.
    pub page: u32,
    /// One rectangle per line the passage covers, in reading order.
    pub rects: Vec<PageRect>,
    /// A point comment: its one rectangle is a zero-width spot.
    pub point: bool,
}

/// An open document's unlocked DOCX, shared in Rust without sending its
/// decrypted bytes across the bridge.
#[derive(uniffi::Object)]
pub struct UnlockedDocx(Source);

impl UnlockedDocx {
    pub(crate) fn new(source: Source) -> Arc<Self> {
        Arc::new(Self(source))
    }
}

#[derive(uniffi::Enum)]
pub enum DocxInput {
    File {
        bytes: Vec<u8>,
        password: Option<String>,
    },
    Unlocked {
        source: Arc<UnlockedDocx>,
    },
}

#[uniffi::export]
pub fn docx_preview_max_input_bytes() -> u64 {
    docx_preview::MAX_INPUT_BYTES
}

/// A rendered DOCX original. Its PDF lives as long as the object.
#[derive(uniffi::Object)]
pub struct DocxOriginal {
    preview: DocxPreview,
    unlocked: Option<Arc<UnlockedDocx>>,
}

// One render at a time: two would hold two documents' layouts in memory.
static RENDER: Mutex<()> = Mutex::new(());

#[uniffi::export]
impl DocxOriginal {
    /// Draws the DOCX bytes and reads the PDF's marks in memory. Call off
    /// the main thread. A reopened locked file asks via NeedsPassword.
    #[uniffi::constructor]
    pub fn render(
        input: DocxInput,
        marks: Box<dyn CommentMarkReader>,
    ) -> Result<Arc<Self>, CoreError> {
        let _one = RENDER.lock().unwrap_or_else(|e| e.into_inner());
        let (source, opened_file) = match input {
            DocxInput::File { bytes, password } => {
                let password = password.map(Password::new);
                let source = Source::new("original.docx".into(), None, bytes);
                if source.bytes().len() as u64 > docx_preview::MAX_INPUT_BYTES {
                    return Err(render_error(PreviewError::InputTooLarge, &source));
                }
                (source.unlock(password.as_ref())?, true)
            }
            DocxInput::Unlocked { source } => (source.0.clone(), false),
        };
        // Phones offer no hidden-text toggle: the page is as Word prints it.
        let preview = catch_unwind(AssertUnwindSafe(|| {
            docx_preview::render_in_process(
                &source,
                Arc::new(AtomicBool::new(false)),
                |pdf| {
                    Ok(marks
                        .comment_marks(pdf.as_ref().to_vec())
                        .into_iter()
                        .map(|mark| LinkMark {
                            page: mark.page as usize,
                            rect: AnchorRect {
                                x: mark.rect.x,
                                y: mark.rect.y,
                                w: mark.rect.w,
                                h: mark.rect.h,
                            },
                            target: mark.target,
                        })
                        .collect())
                },
                RenderOptions::default(),
                None,
            )
        }))
        .unwrap_or_else(|_| Err(PreviewError::Render("the renderer stopped".into())))
        .map_err(|error| render_error(error, &source))?;
        Ok(Arc::new(Self {
            preview,
            unlocked: (opened_file && source.unlocked()).then(|| UnlockedDocx::new(source)),
        }))
    }

    pub fn pdf_bytes(&self) -> Vec<u8> {
        self.preview.pdf.as_ref().to_vec()
    }

    /// The unlock obtained on the Original's password card. The document
    /// keeps it while open, including when the Original pane is hidden.
    pub fn unlocked_source(&self) -> Option<Arc<UnlockedDocx>> {
        self.unlocked.clone()
    }

    /// What the rendering left out or may show incompletely.
    pub fn warnings(&self) -> Vec<String> {
        self.preview.warnings.clone()
    }

    pub fn comments(&self) -> Vec<OriginalComment> {
        self.preview
            .comments
            .iter()
            .map(|c| OriginalComment {
                id: c.id.clone(),
                author: c.author.clone(),
                date: c.date.clone(),
                text: c.text.clone(),
                quote: c.anchor_text.clone(),
                parent: c.parent.clone(),
                resolved: c.resolved,
            })
            .collect()
    }

    pub fn anchors(&self) -> Vec<CommentAnchor> {
        self.preview
            .anchors
            .iter()
            .map(|a| CommentAnchor {
                id: a.id.clone(),
                page: a.page as u32,
                rects: a
                    .rects
                    .iter()
                    .map(|r| PageRect {
                        x: r.x,
                        y: r.y,
                        w: r.w,
                        h: r.h,
                    })
                    .collect(),
                point: a.point,
            })
            .collect()
    }
}

fn render_error(error: PreviewError, source: &Source) -> CoreError {
    let mut message = error.to_string();
    // The Original normally shows comments omitted from the Markdown.
    // If a DOCX can't draw, its failure still gives their count.
    if !matches!(error, PreviewError::InputTooLarge)
        && let Some(count) = mdoc_import::import::source_comments_not_shown(source)
    {
        message.push('\n');
        message.push_str(&count);
    }
    CoreError::Import { message }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document_session::{DocumentSession, ImportOptions};
    use std::path::{Path, PathBuf};

    /// A new, empty folder under the system temporary folder, removed when
    /// dropped. Tests never touch the app's real data.
    struct Scratch(PathBuf);

    impl Scratch {
        fn new() -> Self {
            use std::sync::atomic::{AtomicU64, Ordering};
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let path = std::env::temp_dir().join(format!(
                "mdoc-ffi-test-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn fixture(name: &str) -> String {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures")
            .join(name)
            .display()
            .to_string()
    }

    const PASSWORD: &str = "Petrov-2026";

    /// The session hands its unlock to the open document. Both that path
    /// and reopening with a password render without writing to TMPDIR.
    #[cfg(not(target_os = "android"))]
    #[test]
    fn a_locked_docx_original_leaves_the_temp_folder_empty() {
        const CHILD: &str = "MDOC_FFI_LOCKED_ORIGINAL_TEST";
        const FIXTURE: &str = "MDOC_FFI_LOCKED_ORIGINAL_FIXTURE";
        if std::env::var_os(CHILD).is_some() {
            struct Marks;
            impl CommentMarkReader for Marks {
                fn comment_marks(&self, pdf: Vec<u8>) -> Vec<CommentMark> {
                    assert!(pdf.starts_with(b"%PDF-"));
                    vec![CommentMark {
                        page: 0,
                        rect: PageRect {
                            x: 0.1,
                            y: 0.1,
                            w: 0.2,
                            h: 0.02,
                        },
                        target: "0".into(),
                    }]
                }
            }

            assert_eq!(
                std::env::temp_dir(),
                Path::new(&std::env::var_os("TMPDIR").unwrap())
            );
            let fixture = std::env::var(FIXTURE).unwrap();
            let check_original = |original: &DocxOriginal| {
                assert!(original.pdf_bytes().starts_with(b"%PDF-"));
                let anchor = &original.anchors()[0];
                assert_eq!(anchor.id, "0");
                assert_eq!(anchor.page, 0);
                assert_eq!(anchor.rects[0].x, 0.1);
                assert!(
                    std::fs::read_dir(std::env::temp_dir())
                        .unwrap()
                        .next()
                        .is_none()
                );
            };
            // Beside the temporary folder, where the test looks for copies.
            let folder = std::env::temp_dir().with_extension("vault");
            let vault = folder.display().to_string();
            let vault = crate::vault::Vault::open(vault, vec![3; 32]).unwrap();
            std::fs::remove_dir_all(folder).unwrap();
            let session = DocumentSession::new(vault);
            session
                .import_file(
                    fixture.clone(),
                    ImportOptions {
                        password: Some(PASSWORD.into()),
                        ..ImportOptions::default()
                    },
                    None,
                )
                .unwrap();
            let source = session
                .take_unlocked_docx()
                .expect("the import hands over the unlock");
            assert!(session.take_unlocked_docx().is_none());
            let original =
                DocxOriginal::render(DocxInput::Unlocked { source }, Box::new(Marks)).unwrap();
            check_original(&original);
            assert!(original.unlocked_source().is_none());

            let render_reopened = |password: Option<String>| {
                DocxOriginal::render(
                    DocxInput::File {
                        bytes: std::fs::read(&fixture).unwrap(),
                        password,
                    },
                    Box::new(Marks),
                )
            };
            assert!(matches!(
                render_reopened(None),
                Err(CoreError::NeedsPassword)
            ));
            assert!(matches!(
                render_reopened(Some("wrong".into())),
                Err(CoreError::WrongPassword)
            ));
            let original = render_reopened(Some(PASSWORD.into())).unwrap();
            check_original(&original);
            assert!(original.unlocked_source().is_some());
            return;
        }

        let input = Scratch::new();
        let encrypted = input.path().join("comments.docx");
        let plain = std::fs::read(fixture("docx-preview/comments.docx")).unwrap();
        std::fs::write(
            &encrypted,
            craft_offcrypto::encrypt_with_spin_count(&plain, PASSWORD, 1000).unwrap(),
        )
        .unwrap();
        let empty = Scratch::new();
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "original::tests::a_locked_docx_original_leaves_the_temp_folder_empty",
                "--nocapture",
            ])
            .env(CHILD, "1")
            .env(FIXTURE, encrypted)
            .env("TMPDIR", empty.path())
            .env("TEMP", empty.path())
            .env("TMP", empty.path())
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{stdout}\n{stderr}"
        );
        assert!(std::fs::read_dir(empty.path()).unwrap().next().is_none());
    }
}
