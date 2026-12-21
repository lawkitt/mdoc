//! The Original pane's preview: a document's source (a PDF, a DOCX or an
//! image) drawn as pages, with its comments and its unlock. The preview
//! shown and a replacement loading behind it have independent lifetimes.
//! Failure preserves the displayed preview; committing releases old PDF
//! data before deleting its temporary DOCX backing file.
use crate::document::text;
pub(crate) use crate::document::text::{DOCX_NOTE, NO_PREVIEW, UNREADABLE_SOURCE, docx_message};
use crate::{
    document::comment_rail::CommentRail,
    document::{Background, DocumentView},
    ui::style::Theme,
    ui::text_field,
    workspace,
};
use gpui::{App, Context, Entity, Focusable, Subscription, Window, actions, prelude::*};
use gpui_pdf::{HeaderToggle, PdfData, PdfSource, PdfView, ViewOptions};
use mdoc_import::{
    comments::Comment,
    docx_preview, image_pdf,
    import::{self, Source, SourceStamp},
};
use mdoc_store::{session_store, settings};
use pdf_inspector::PdfAnnotation;
use std::{
    cell::Cell,
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};
actions!(mdoc, [RetryPreview]);

/// The DOCX worker's reader for the comment marks in the PDF it rendered
/// (`docx_preview::MarkReader`): the anchors' rectangles, read through
/// gpui-pdf from the PDF's bytes, shared without a copy.
pub(crate) fn read_comment_marks(
    pdf: &import::SharedBytes,
) -> Result<Vec<docx_preview::LinkMark>, String> {
    let doc =
        gpui_pdf::parse(PdfData::from(Arc::new(pdf.clone()))).map_err(|e| format!("{e:?}"))?;
    Ok(gpui_pdf::link_marks(&doc)
        .into_iter()
        .map(|m| docx_preview::LinkMark {
            page: m.page,
            rect: docx_preview::AnchorRect {
                x: m.x,
                y: m.y,
                w: m.w,
                h: m.h,
            },
            target: m.target,
        })
        .collect())
}

/// Give the preview's find bar a text input, so typing goes through the
/// text-input path and IME works.
pub(crate) fn attach_search_field(
    pdf: &mut PdfView,
    cx: &mut Context<PdfView>,
) -> Entity<text_field::SearchInput> {
    let accent = pdf.focus_accent();
    let field = cx.new(|cx| {
        text_field::SearchInput::new(cx)
            .with_focus_accent(accent)
            .with_key_context("PreviewSearch")
            .with_placeholder(text::FIND)
            .with_label(text::FIND_IN_PREVIEW)
    });
    let focus = field.read(cx).focus_handle(cx);
    pdf.set_search_field(field.clone(), focus, |field| field.value().to_owned(), cx);
    field
}

/// What an import read from a source's comments or annotations, and when.
#[derive(Clone)]
struct ImportedComments {
    source: PathBuf,
    stamp: SourceStamp,
    comments: Arc<Vec<Comment>>,
    annotations: Arc<Vec<PdfAnnotation>>,
    /// A DOCX's bytes as its import read them, within the preview's limit:
    /// its preview renders these, not the file.
    docx: Option<Source>,
}

impl ImportedComments {
    fn unchanged(&self) -> bool {
        SourceStamp::of(&self.source) == Some(self.stamp)
    }

    /// The comments, and a DOCX's bytes, while the file is still the one
    /// the import read; a changed file's cards come from its own reading,
    /// as its anchors do.
    fn current(self) -> Option<(Arc<Vec<Comment>>, Option<Source>)> {
        self.unchanged().then_some((self.comments, self.docx))
    }

    /// A PDF's annotations, likewise.
    fn current_annotations(self) -> Option<Arc<Vec<PdfAnnotation>>> {
        self.unchanged().then_some(self.annotations)
    }
}

struct PendingPreview {
    pdf: Entity<PdfView>,
    docx: Option<docx_preview::DocxPreview>,
    _subscription: Subscription,
}

/// Where the Original's password card stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OriginalPassword {
    Asking,
    /// The last password tried was wrong.
    Wrong,
    /// A password is being tried.
    Unlocking,
}

/// Why a password typed on the Original's card opened nothing.
enum UnlockFailure {
    Wrong,
    /// The pane's message, and whether another attempt can succeed.
    Message(String, bool),
}

/// What a DOCX job ends with.
enum DocxJob {
    Rendered(docx_preview::DocxPreview),
    /// The file is locked and the tab holds no unlock for it.
    Locked,
}

#[derive(Default)]
pub(crate) struct PreviewState {
    header_language: crate::i18n::Language,
    split_ratio: Option<f32>,
    visible: bool,
    /// An Original tool chosen from View or the palette before the pages
    /// loaded; it runs once they have (#1436).
    pub(crate) pending_tool: Option<crate::document::OriginalTool>,
    queued: bool,
    /// Committed attachment; source is the current request/retry target.
    attachment: Option<PathBuf>,
    restore_position: Option<(usize, f32, session_store::PreviewFit)>,
    pdf: Option<Entity<PdfView>>,
    docx: Option<docx_preview::DocxPreview>,
    /// The DOCX's comments or the PDF's annotations beside its page, when
    /// it has any.
    comments: Option<Entity<CommentRail>>,
    /// The comments this tab's import read from its source, with the
    /// source's stamp then, so the cards show what the left-out line
    /// counted; a Source shown without an import here, or changed since,
    /// reads its own.
    imported_comments: Option<ImportedComments>,
    /// The shown PDF's annotations that carry text: the import's while the
    /// file is unchanged, else its own reading.
    annotations: Option<(PathBuf, Arc<Vec<PdfAnnotation>>)>,
    /// Reads `annotations` beside the page's own load.
    annotation_read: Option<gpui::Task<()>>,
    /// Reads a locked PDF's bytes for its page, which opens them in memory
    /// with the tab's password.
    locked_read: Option<gpui::Task<()>>,
    /// A password typed on the Original's card, tried by the current load:
    /// the tab keeps it once the page opens with it.
    trial: Option<import::Password>,
    /// A PDF whose annotations could not be read: its page keeps its own
    /// drawing of them, since no rail shows them.
    /// Whether the read had a password: a locked PDF read without one
    /// reads again once the tab has its password.
    unread_annotations: Option<(PathBuf, bool)>,
    pending: Option<PendingPreview>,
    /// The current request shows the source as a PDF, whatever its name
    /// (an import found a PDF in a `.docx`): its annotations' rail shows
    /// its comments.
    pdf_source: bool,
    message: Option<String>,
    /// A locked DOCX the tab holds no unlock for (a reopened one): the pane
    /// asks for its password (#1024 decision 6, "the Original asks again").
    password: Option<OriginalPassword>,
    loading: bool,
    retryable: bool,
    /// The last request failed. Unlike `retryable`, this includes failures
    /// another attempt can't fix; the sidebar's warning follows it.
    failed: bool,
    source: Option<PathBuf>,
    cancel: Option<Arc<AtomicBool>>,
    generation: u64,
    subscription: Option<Subscription>,
    /// Copies from the shown pages, put on the clipboard as hand copies.
    copies: Option<Subscription>,
    /// The clipboard when the last copy from the pages was asked for: a copy
    /// that finishes after another write drops itself.
    copy_stamp: Option<crate::app::clipboard::Stamp>,
}

impl PreviewState {
    pub(crate) fn split_ratio(&self) -> Option<f32> {
        self.split_ratio
    }

    pub(crate) fn visible(&self) -> bool {
        self.visible
    }

    /// A DOCX job waits for the preview worker.
    pub(crate) fn queued(&self) -> bool {
        self.queued
    }

    /// The committed attachment; `source` is the current request.
    pub(crate) fn attachment(&self) -> Option<&PathBuf> {
        self.attachment.as_ref()
    }

    pub(crate) fn source(&self) -> Option<&PathBuf> {
        self.source.as_ref()
    }

    pub(crate) fn pdf(&self) -> Option<&Entity<PdfView>> {
        self.pdf.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn docx(&self) -> Option<&docx_preview::DocxPreview> {
        self.docx.as_ref()
    }

    #[cfg(any(
        test,
        all(
            debug_assertions,
            feature = "headless-renders",
            any(target_os = "macos", target_os = "windows")
        )
    ))]
    pub(crate) fn comment_rail(&self) -> Option<&Entity<CommentRail>> {
        self.comments.as_ref()
    }

    /// The comments show beside the page now: the "comments" F6 region.
    pub(crate) fn comments_shown(&self, cx: &App) -> bool {
        self.comments
            .as_ref()
            .is_some_and(|rail| rail.read(cx).shown())
    }

    /// A rendering of the source shows its comments: a DOCX or a PDF whose
    /// preview has not failed and isn't waiting for a password.
    pub(crate) fn renders_comments(&self) -> bool {
        !self.failed
            && self.password.is_none()
            && (self.pdf_source
                || self
                    .source
                    .as_ref()
                    .and_then(|p| p.extension())
                    .is_some_and(|e| {
                        e.eq_ignore_ascii_case("docx") || e.eq_ignore_ascii_case("pdf")
                    }))
    }

    /// An import of `source` read `comments` (office documents) or
    /// `annotations` (PDF): its rendering's cards while the file is
    /// unchanged, and a DOCX's page too.
    pub(crate) fn imported(
        &mut self,
        source: &Source,
        comments: Vec<Comment>,
        annotations: Vec<PdfAnnotation>,
    ) {
        if self
            .unread_annotations
            .as_ref()
            .is_some_and(|(path, _)| *path == source.path)
        {
            self.unread_annotations = None;
        }
        // Past its limit the preview refuses the file, so none are kept;
        // a locked file's unlocked bytes stay with the tab's unlock, their
        // one holder, which the preview renders in memory.
        let docx = (source
            .path
            .extension()
            .is_some_and(|extension| extension.eq_ignore_ascii_case("docx"))
            && !source.unlocked()
            && source.bytes().len() as u64 <= docx_preview::MAX_INPUT_BYTES)
            .then(|| source.clone());
        self.imported_comments = source.stamp.map(|stamp| ImportedComments {
            source: source.path.clone(),
            stamp,
            comments: Arc::new(comments),
            annotations: Arc::new(annotations),
            docx,
        });
    }

    /// The PDF shown has other annotations than an import of `source`
    /// read: the file changed since it loaded.
    pub(crate) fn shows_other_annotations(
        &self,
        source: &Path,
        annotations: &[PdfAnnotation],
    ) -> bool {
        self.pdf_source
            && self
                .annotations
                .as_ref()
                .is_some_and(|(path, shown)| path == source && shown.as_slice() != annotations)
    }

    /// A PDF source's annotations are in: the rail beside its pages once
    /// they have loaded too. True when the rail appeared.
    pub(crate) fn attach_pdf_comments(
        &mut self,
        theme: Rc<Cell<Theme>>,
        region: gpui::FocusHandle,
        window: &mut Window,
        cx: &mut Context<DocumentView>,
    ) -> bool {
        if self.comments.is_some() || self.docx.is_some() {
            return false;
        }
        let (Some(pdf), Some(source)) = (self.pdf.as_ref(), self.attachment.as_ref()) else {
            return false;
        };
        let Some(annotations) = self
            .annotations
            .as_ref()
            .filter(|(path, annotations)| path == source && !annotations.is_empty())
            .map(|(_, annotations)| annotations.clone())
        else {
            return false;
        };
        let frames = pdf.read(cx).page_frames();
        let (comments, anchors) = crate::document::pdf_comments::rail_input(&annotations, &frames);
        let pdf = pdf.clone();
        self.comments = Some(
            cx.new(|cx| CommentRail::new(&comments, &anchors, &pdf, theme, region, window, cx)),
        );
        true
    }

    /// The comments an import here read from `source`, if any.
    fn imported_comments(&self, source: &Path) -> Option<ImportedComments> {
        self.imported_comments
            .as_ref()
            .filter(|known| known.source == source)
            .cloned()
    }

    /// Passages of hidden text in the DOCX shown.
    fn hidden_text(&self) -> usize {
        self.docx.as_ref().map_or(0, |docx| docx.hidden_text)
    }

    /// The pane's one plain message, if any.
    pub(crate) fn message(&self) -> Option<&String> {
        self.message.as_ref()
    }

    pub(crate) fn loading(&self) -> bool {
        self.loading
    }

    /// Another attempt can succeed, so Retry shows.
    pub(crate) fn retryable(&self) -> bool {
        self.retryable
    }

    /// The last request failed; the sidebar's warning follows it.
    pub(crate) fn failed(&self) -> bool {
        self.failed
    }

    pub(crate) fn generation(&self) -> u64 {
        self.generation
    }

    /// A tab's preview as its session record saved it.
    pub(crate) fn restore(
        &mut self,
        attachment: Option<PathBuf>,
        visible: bool,
        split_ratio: Option<f32>,
        position: Option<(usize, f32, session_store::PreviewFit)>,
    ) {
        self.source = attachment.clone();
        self.attachment = attachment;
        self.visible = visible;
        self.split_ratio = split_ratio;
        self.restore_position = position;
    }

    /// Take `path` as the tab's source before anything loads it. It shows
    /// only when Original is chosen: Compare is explicit (ADR 0131).
    pub(crate) fn show_source(&mut self, path: PathBuf) {
        self.source = Some(path.clone());
        self.attachment = Some(path);
    }

    /// The source can't be shown at all, its original not opening: the
    /// pane shows `message` in its place, and the sidebar warns.
    pub(crate) fn unavailable(&mut self, message: String) {
        self.invalidate();
        self.source = None;
        self.attachment = None;
        self.loading = false;
        self.visible = true;
        self.failed = true;
        self.message = Some(message);
    }

    /// `path` has no preview: the pane says so.
    pub(crate) fn no_preview(&mut self, path: PathBuf) {
        self.attachment = Some(path.clone());
        self.source = Some(path);
        self.message = Some(NO_PREVIEW.into());
    }

    /// The Original asks for the password of the locked DOCX the current
    /// request found, and whether a wrong one was tried.
    pub(crate) fn password(&self) -> Option<OriginalPassword> {
        self.password
    }

    /// The current request found a locked DOCX the tab holds no unlock for:
    /// the pane asks for its password instead of a rendering. False when a
    /// newer request replaced it.
    fn ask_password(&mut self, generation: u64, window: &mut Window, cx: &mut App) -> bool {
        if !self.is_current(generation) {
            return false;
        }
        self.cancel_job();
        self.pending = None;
        self.release_loaded(window, cx);
        self.loading = false;
        self.queued = false;
        self.attachment = self.source.clone();
        self.password = Some(OriginalPassword::Asking);
        true
    }

    /// The password typed on the Original's card is being tried: the
    /// request it answers, and the file.
    fn begin_unlock(&mut self) -> Option<(u64, PathBuf)> {
        match self.password {
            Some(OriginalPassword::Asking | OriginalPassword::Wrong) => {
                self.password = Some(OriginalPassword::Unlocking);
                Some((self.generation, self.source.clone()?))
            }
            _ => None,
        }
    }

    /// The password tried for `generation` failed: the card asks again
    /// after a wrong one, else the pane says why. False when a newer
    /// request replaced it.
    fn unlock_failed(&mut self, generation: u64, failure: UnlockFailure) -> bool {
        if self.generation != generation || self.password != Some(OriginalPassword::Unlocking) {
            return false;
        }
        match failure {
            UnlockFailure::Wrong => self.password = Some(OriginalPassword::Wrong),
            UnlockFailure::Message(message, retryable) => {
                self.password = None;
                self.retryable = retryable;
                self.failed = true;
                self.message = Some(message);
            }
        }
        true
    }

    /// A source without a preview was checked for `generation`; it is
    /// `readable` or not. False when a newer request replaced it.
    pub(crate) fn checked(&mut self, generation: u64, readable: bool) -> bool {
        if self.generation != generation {
            return false;
        }
        self.loading = false;
        self.retryable = !readable;
        self.failed = !readable;
        self.message = Some(
            if readable {
                NO_PREVIEW
            } else {
                UNREADABLE_SOURCE
            }
            .into(),
        );
        true
    }

    pub(crate) fn show(&mut self) {
        self.visible = true;
    }

    /// Hide the pane; returns whether it was showing.
    pub(crate) fn hide(&mut self) -> bool {
        std::mem::take(&mut self.visible)
    }

    pub(crate) fn clear_message(&mut self) {
        self.message = None;
    }

    /// The split between Markdown and the original was dragged.
    pub(crate) fn set_split(&mut self, ratio: f32) {
        self.split_ratio = Some(ratio.clamp(0.25, 0.75));
    }

    /// Show `source` as failed with `message`, for renders of failure states.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn show_failure(&mut self, source: PathBuf, message: String) {
        self.show_source(source);
        self.retryable = false;
        self.failed = true;
        self.message = Some(message);
    }

    /// Show `source` as a locked DOCX whose Original asks for its
    /// password (again after a wrong one), for renders of that card.
    #[cfg(all(
        debug_assertions,
        feature = "headless-renders",
        any(target_os = "macos", target_os = "windows")
    ))]
    pub(crate) fn show_password(&mut self, source: PathBuf, wrong: bool) {
        self.show_source(source);
        self.password = Some(if wrong {
            OriginalPassword::Wrong
        } else {
            OriginalPassword::Asking
        });
    }

    fn cancel_job(&mut self) {
        if let Some(cancel) = self.cancel.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn invalidate(&mut self) {
        self.cancel_job();
        self.annotation_read = None;
        self.locked_read = None;
        self.trial = None;
        self.pending = None;
        self.generation = self.generation.wrapping_add(1);
        self.message = None;
        self.password = None;
        self.retryable = false;
        self.failed = false;
        self.queued = false;
    }

    fn begin(&mut self, path: PathBuf) -> u64 {
        if self.attachment.as_ref() != Some(&path) {
            self.restore_position = None;
        }
        self.invalidate();
        self.source = Some(path);
        self.pdf_source = false;
        self.loading = true;
        self.generation
    }

    fn is_current(&self, generation: u64) -> bool {
        self.loading && self.generation == generation
    }

    /// Ends the current request with one plain `message`; Retry shows only
    /// when `retryable`, that is, when another attempt can succeed.
    fn fail(&mut self, generation: u64, message: String, retryable: bool) -> bool {
        if !self.is_current(generation) {
            return false;
        }
        self.cancel_job();
        self.pending = None;
        self.loading = false;
        self.queued = false;
        self.retryable = retryable;
        self.failed = true;
        self.message = Some(message);
        // A password the failed load was trying proved nothing.
        self.trial = None;
        true
    }

    fn accept(
        &mut self,
        generation: u64,
        theme: Rc<Cell<Theme>>,
        region: gpui::FocusHandle,
        window: &mut Window,
        cx: &mut Context<DocumentView>,
    ) -> bool {
        if !self.is_current(generation) {
            return false;
        }
        let Some(pending) = self.pending.take() else {
            return false;
        };
        self.release_loaded(window, cx);
        self.cancel = None;
        self.loading = false;
        self.queued = false;
        self.attachment = self.source.clone();
        self.retryable = false;
        self.failed = false;
        self.message = pending
            .docx
            .as_ref()
            .and_then(|d| (!d.warnings.is_empty()).then(|| d.warnings.join(" ")));
        self.comments = pending
            .docx
            .as_ref()
            .filter(|d| !d.comments.is_empty())
            .map(|d| {
                cx.new(|cx| {
                    CommentRail::new(
                        &d.comments,
                        &d.anchors,
                        &pending.pdf,
                        theme.clone(),
                        region.clone(),
                        window,
                        cx,
                    )
                })
            });
        self.docx = pending.docx;
        self.subscription = Some(cx.observe(&pending.pdf, |_, _, cx| cx.notify()));
        // The source selection's right-click items (#1562).
        let weak = cx.entity().downgrade();
        pending.pdf.update(cx, |pdf, _| {
            pdf.set_selection_items(Rc::new(move |text, cx| {
                weak.upgrade().map_or_else(Vec::new, |view| {
                    DocumentView::source_selection_items(&view, text, cx)
                })
            }))
        });
        self.copies = Some(cx.subscribe(&pending.pdf, |this, _, event, cx| {
            use crate::app::clipboard;
            match event {
                gpui_pdf::PdfEvent::CopyRequested => {
                    this.preview.copy_stamp = Some(clipboard::stamp())
                }
                // Dropped when the clipboard was written since Copy was
                // asked for; the stamp goes either way.
                gpui_pdf::PdfEvent::Copy(copy)
                    if this.preview.copy_stamp.take() == Some(clipboard::stamp()) =>
                {
                    let item = this.source_copy_item(copy, cx);
                    clipboard::write(cx, item);
                    cx.emit(crate::workspace::TabEvent::Left(copy.text.clone()));
                }
                _ => {}
            }
        }));
        if let Some((page, zoom, fit)) = self.restore_position.take() {
            pending.pdf.update(cx, |pdf, cx| {
                pdf.set_zoom(zoom, cx);
                match fit {
                    session_store::PreviewFit::Width => pdf.fit_width(cx),
                    session_store::PreviewFit::Page => pdf.fit_page(cx),
                    session_store::PreviewFit::Manual => {}
                }
                pdf.go_to_page(page, cx);
            });
        }
        self.pdf = Some(pending.pdf);
        self.attach_pdf_comments(theme, region, window, cx);
        true
    }

    fn release_loaded(&mut self, window: &mut Window, cx: &mut App) {
        self.subscription = None;
        self.copies = None;
        if let Some(pdf) = self.pdf.take() {
            pdf.update(cx, |pdf, cx| pdf.release(window, cx));
        }
        self.docx = None;
        self.comments = None;
    }

    fn close(&mut self, window: &mut Window, cx: &mut App) {
        self.invalidate();
        self.loading = false;
        self.source = None;
        self.attachment = None;
        self.visible = false;
        self.queued = false;
        self.release_loaded(window, cx);
    }
}

impl Drop for PreviewState {
    fn drop(&mut self) {
        self.cancel_job();
    }
}

/// The Source pane's app-wide display choices (Settings' General choices).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SourceDisplay {
    /// "💬 N": comments beside the page.
    pub comments: bool,
    /// "Hidden text (N)": Word's hidden text drawn in place.
    pub hidden_text: bool,
}

impl DocumentView {
    pub(super) fn refresh_source_language(&mut self, cx: &mut Context<Self>) {
        if self.preview.pdf.is_some()
            && self.preview.header_language != crate::i18n::Language::active()
        {
            self.sync_source_controls(cx);
        }
    }

    /// The Source header's "💬 N" and "Hidden text (N)", and the rail,
    /// follow Show comments and Show hidden text.
    pub(crate) fn sync_source_controls(&mut self, cx: &mut Context<Self>) {
        let display = self.source_display();
        let Some(pdf) = self.preview.pdf().cloned() else {
            return;
        };
        self.preview.header_language = crate::i18n::Language::active();
        let comments = self.preview.comments.clone();
        if let Some(rail) = &comments {
            rail.update(cx, |rail, cx| rail.set_shown(display.comments, cx));
        }
        let count = comments.map_or(0, |rail| rail.read(cx).comment_count());
        let hidden = self.preview.hidden_text();
        let owner = cx.entity().downgrade();
        let toggle = move |change: SourceDisplay| {
            let owner = owner.clone();
            Rc::new(move |_: &mut Window, cx: &mut App| {
                let _ = owner.update(cx, |_, cx| {
                    cx.emit(workspace::TabEvent::SourceDisplay(change));
                });
            }) as gpui_pdf::ActionFn
        };
        let mut toggles = Vec::new();
        if count > 0 {
            toggles.push(HeaderToggle {
                id: "source-comments",
                label: text::comments_toggle(count).into(),
                description: if display.comments {
                    crate::i18n::t(text::HIDE_COMMENTS)
                } else {
                    crate::i18n::t(text::SHOW_COMMENTS)
                }
                .into(),
                on: display.comments,
                action: toggle(SourceDisplay {
                    comments: !display.comments,
                    ..display
                }),
            });
        }
        if hidden > 0 {
            toggles.push(HeaderToggle {
                id: "source-hidden-text",
                label: text::hidden_text(hidden).into(),
                description: if display.hidden_text {
                    crate::i18n::t(text::HIDE_HIDDEN_TEXT)
                } else {
                    crate::i18n::t(text::SHOW_HIDDEN_TEXT)
                }
                .into(),
                on: display.hidden_text,
                action: toggle(SourceDisplay {
                    hidden_text: !display.hidden_text,
                    ..display
                }),
            });
        }
        pdf.update(cx, |pdf, cx| {
            if let Some(source) = self.preview.attachment.as_ref() {
                let name = source.file_name().unwrap_or_default().to_string_lossy();
                pdf.set_display_name(text::source_name(name), cx);
                pdf.set_source_note(
                    self.preview
                        .docx
                        .is_some()
                        .then(|| crate::i18n::t(DOCX_NOTE).into()),
                    cx,
                );
            }
            pdf.set_header_toggles(toggles, cx)
        });
    }

    /// Show comments or Show hidden text changed, here or in another tab:
    /// the rail follows, and a DOCX with hidden text is drawn again in the
    /// same place.
    pub(crate) fn source_display_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.sync_source_controls(cx);
        let display = self.source_display();
        let redraw = self.preview.docx.as_ref().is_some_and(|docx| {
            docx.hidden_text > 0 && docx.options.show_hidden_text != display.hidden_text
        });
        if !redraw || self.preview.loading {
            return;
        }
        if let Some(pdf) = self.preview.pdf.as_ref() {
            let pdf = pdf.read(cx);
            let (page, zoom) = pdf.reading_position();
            let fit = match pdf.fit_mode() {
                Some(gpui_pdf::FitMode::Width) => session_store::PreviewFit::Width,
                Some(gpui_pdf::FitMode::Page) => session_store::PreviewFit::Page,
                None => session_store::PreviewFit::Manual,
            };
            self.preview.restore_position = Some((page, zoom, fit));
        }
        if let Some(path) = self.preview.attachment.clone() {
            self.open_docx(path, window, cx);
        }
    }

    /// Next comment: scroll to it and focus its card.
    pub(crate) fn next_comment(
        &mut self,
        _: &crate::document::comment_rail::NextComment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(rail) = self.preview.comments.clone() {
            rail.update(cx, |rail, cx| rail.step(true, window, cx));
        }
    }

    /// Previous comment: scroll to it and focus its card.
    pub(crate) fn previous_comment(
        &mut self,
        _: &crate::document::comment_rail::PreviousComment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(rail) = self.preview.comments.clone() {
            rail.update(cx, |rail, cx| rail.step(false, window, cx));
        }
    }

    /// The left-out line: what the Markdown leaves out, comments counted
    /// only while no rendering shows them.
    pub(crate) fn left_out(&self) -> Option<String> {
        let comments = self
            .session
            .comments_left_out
            .clone()
            .filter(|_| !self.preview.renders_comments());
        let lines: Vec<String> = [self.session.left_out.clone(), comments]
            .into_iter()
            .flatten()
            .collect();
        (!lines.is_empty()).then(|| lines.join(" "))
    }

    /// Show comments and Show hidden text, as Settings holds them now.
    pub(crate) fn source_display(&self) -> SourceDisplay {
        let defaults = settings::GeneralConfig::default();
        let general = self
            .preferences
            .borrow()
            .current
            .as_ref()
            .map_or(defaults, |p| p.general);
        SourceDisplay {
            comments: general.show_comments,
            hidden_text: general.show_hidden_text,
        }
    }

    pub(crate) fn toggle_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preview.visible = !self.preview.visible;
        if !self.preview.visible && self.active && self.lifecycle.ready() {
            if self.lifecycle.source_only() {
                window.focus(&self.focus, cx);
            } else {
                window.focus(&self.editor.read(cx).focus_handle(cx), cx);
            }
        }
        if self.preview.visible
            && self.preview.pdf.is_none()
            && !self.preview.loading
            && let Some(path) = self
                .preview
                .attachment
                .clone()
                .or(self.preview.source.clone())
        {
            self.open_path(path, window, cx);
        }
        cx.notify();
    }

    pub(crate) fn close_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.preview.close(window, cx);
    }

    pub(crate) fn begin_preview(&mut self, path: PathBuf) -> u64 {
        self.error = None;
        self.preview.begin(path)
    }

    /// Load the preview drawing `source`, which may be bytes in memory
    /// with a password, for the document at `path`.
    pub(crate) fn load_preview_source(
        &mut self,
        path: PathBuf,
        source: PdfSource,
        docx: Option<docx_preview::DocxPreview>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let theme = self.theme.clone();
        let with_password = matches!(
            source,
            PdfSource::Bytes {
                password: Some(_),
                ..
            }
        );
        // The page draws its comments itself only when this load's read of
        // them, with or without its password, failed.
        let hide = self.preview.unread_annotations != Some((path.clone(), with_password));
        let pdf = cx.new(|cx| {
            PdfView::with_options(
                source,
                Rc::new(move || theme.get().pdf_style()),
                Rc::new(|| 1.0),
                // The rail shows a PDF's comment annotations; the page
                // doesn't draw them again, unless they couldn't be read.
                ViewOptions {
                    hide_comment_annotations: hide,
                },
                cx,
            )
        });
        // Both source PDFs and converted DOCX previews follow the pane width.
        // Sticky fit responds to sidebar/window resizing until manually zoomed.
        let activity_theme = self.theme.clone();
        pdf.update(cx, |pdf, cx| {
            pdf.set_ui_labels(crate::i18n::t);
            pdf.set_loading_indicator(Rc::new(move |label| {
                crate::ui::activity(label.clone(), label, activity_theme.get()).into_any_element()
            }));
            pdf.fit_width(cx);
            attach_search_field(pdf, cx);
        });
        let owner = cx.entity().downgrade();
        pdf.update(cx, |pdf, _| {
            pdf.set_on_close(Rc::new(move |window, cx| {
                let _ = owner.update(cx, |this, cx| {
                    if this.preview.visible {
                        this.toggle_preview(window, cx);
                    }
                });
            }))
        });
        let generation = self.preview.generation;
        let subscription = cx.subscribe_in(&pdf, window, move |this, pdf, _, window, cx| {
            if !this.preview.is_current(generation) {
                return;
            }
            if pdf.read(cx).is_unsupported_encryption() {
                this.preview
                    .fail(generation, text::PDF_ENCRYPTION_UNSUPPORTED.into(), false);
            } else if pdf.read(cx).load_error().is_some() {
                let retryable = pdf.read(cx).load_error_retryable();
                let message = if retryable {
                    UNREADABLE_SOURCE
                } else {
                    text::PDF_DAMAGED
                };
                this.preview.fail(generation, message.into(), retryable);
            } else if pdf.read(cx).is_locked()
                && !with_password
                && let Some(password) = this.pdf_password(&path)
            {
                // The tab has a password now that it lacked when this load
                // began (an import proved it meanwhile): load with that.
                this.open_locked_pdf(path.clone(), password, false, window, cx);
                return;
            } else if pdf.read(cx).is_locked() {
                // The Original asks on its card (#1024 decision 6); a
                // password tried here and refused is a wrong one.
                this.preview.trial = None;
                if this.preview.ask_password(generation, window, cx) && with_password {
                    this.preview.password = Some(OriginalPassword::Wrong);
                    this.focus_original_card = true;
                }
            } else if pdf.read(cx).is_loaded() {
                // A password typed on the Original's card opened it: the tab
                // keeps it, as it keeps one its import was unlocked with.
                if let Some(password) = this.preview.trial.take() {
                    this.import.keep_unlock(import::Unlock::Password {
                        path: path.clone(),
                        password,
                    });
                }
                let region = this.comments_region.clone();
                if this
                    .preview
                    .accept(generation, this.theme.clone(), region, window, cx)
                {
                    // A switch made while this rendering ran draws again.
                    this.source_display_changed(window, cx);
                }
            } else {
                return;
            }
            cx.notify();
        });
        self.preview.pending = Some(PendingPreview {
            pdf,
            docx,
            _subscription: subscription,
        });
        cx.notify();
    }

    /// An image's Original: the PDF the import's image builder makes of
    /// it, built in memory off the UI thread and drawn from bytes. Nothing
    /// is written anywhere.
    pub(crate) fn open_image(
        &mut self,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = self.begin_preview(path.clone());
        let build = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                let source = Source::read(&path)?;
                image_pdf::build(&[source.bytes()], image_pdf::DEFAULT_DPI)
                    .map(|built| built.pdf)
                    .map_err(import::ImportError::Image)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let built = build.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !this.preview.is_current(generation) {
                    return;
                }
                match built {
                    Ok(pdf) => this.show_image_pdf(path, pdf, window, cx),
                    Err(error) => {
                        // A file that can't be read now may be readable
                        // later; a damaged image won't be.
                        let retryable = matches!(
                            error,
                            import::ImportError::Read(_) | import::ImportError::Io(_)
                        );
                        this.preview.fail(generation, error.to_string(), retryable);
                        cx.notify();
                    }
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Draw `pdf`, the image builder's PDF of the image at `path`, as the
    /// current preview request's page.
    pub(crate) fn show_image_pdf(
        &mut self,
        path: PathBuf,
        pdf: Vec<u8>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = PdfSource::Bytes {
            bytes: Arc::new(pdf).into(),
            password: None,
        };
        self.load_preview_source(path, source, None, window, cx);
    }

    /// Show `preview`, the DOCX at `path` drawn in memory: the view opens the
    /// PDF from its bytes, shared without a copy (#1024 decision 3).
    pub(crate) fn load_docx(
        &mut self,
        path: PathBuf,
        preview: docx_preview::DocxPreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let source = PdfSource::Bytes {
            bytes: PdfData::from(Arc::new(preview.pdf.clone())),
            password: None,
        };
        self.load_preview_source(path, source, Some(preview), window, cx);
    }

    pub(crate) fn open_pdf(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.begin_preview(path.clone());
        self.preview.pdf_source = true;
        let password = self.pdf_password(&path);
        self.read_annotations(path.clone(), password.clone(), window, cx);
        match password {
            Some(password) => self.load_locked_pdf(path, password, window, cx),
            None => {
                let source = PdfSource::Path(path.clone());
                self.load_preview_source(path, source, None, window, cx)
            }
        }
    }

    /// The tab's password of the locked PDF at `path`, which every call
    /// that opens it takes (#1024 decision 6).
    pub(crate) fn pdf_password(&self, path: &Path) -> Option<import::Password> {
        let unlock = self.import.unlock()?;
        unlock.opens(path).then(|| unlock.password().cloned())?
    }

    /// [`Self::unlock_original`] of the locked PDF at `path`: `password`
    /// opens its page in memory, and the tab keeps it once the page opens
    /// with it.
    fn unlock_original_pdf(
        &mut self,
        path: PathBuf,
        password: import::Password,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Another password: annotations a wrong one couldn't read, it may.
        if self
            .preview
            .unread_annotations
            .as_ref()
            .is_some_and(|(unread, with_password)| *unread == path && *with_password)
        {
            self.preview.unread_annotations = None;
        }
        self.open_locked_pdf(path, password, true, window, cx);
    }

    /// [`Self::open_pdf`] of the locked PDF at `path` with `password`: the
    /// tab's, or one typed on the Original's card (`trial`), which the tab
    /// keeps once the page opens with it.
    fn open_locked_pdf(
        &mut self,
        path: PathBuf,
        password: import::Password,
        trial: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.begin_preview(path.clone());
        self.preview.pdf_source = true;
        if trial {
            self.preview.trial = Some(password.clone());
        }
        self.read_annotations(path.clone(), Some(password.clone()), window, cx);
        self.load_locked_pdf(path, password, window, cx);
    }

    /// The page of the locked PDF at `path`: its bytes read off-thread, then
    /// opened in memory with `password`. Nothing decrypted is written; the
    /// view decrypts again on each load.
    fn load_locked_pdf(
        &mut self,
        path: PathBuf,
        password: import::Password,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = self.preview.generation;
        let read = cx.background_executor().spawn({
            let path = path.clone();
            async move { Source::read(&path) }
        });
        self.preview.locked_read = Some(cx.spawn_in(window, async move |this, cx| {
            let read = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if !this.preview.is_current(generation) {
                    return;
                }
                match read {
                    Ok(source) => {
                        let source = PdfSource::Bytes {
                            bytes: Arc::new(source.shared_bytes()).into(),
                            password: Some(Arc::new(password) as gpui_pdf::Password),
                        };
                        this.load_preview_source(path, source, None, window, cx);
                    }
                    Err(_) => {
                        this.preview
                            .fail(generation, UNREADABLE_SOURCE.into(), true);
                    }
                }
                cx.notify();
            });
        }));
    }

    /// The shown PDF's annotations, beside the page's own load: the
    /// import's while the file is unchanged, else read as the import
    /// would, with the tab's `password` of a locked one. Whichever of the
    /// two ends last brings the rail.
    fn read_annotations(
        &mut self,
        path: PathBuf,
        password: Option<import::Password>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let read_with = password.is_some();
        if self.preview.unread_annotations == Some((path.clone(), read_with)) {
            return;
        }
        let reopen_with = password.clone();
        let known = self.preview.imported_comments(&path);
        let read = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                known
                    .and_then(ImportedComments::current_annotations)
                    .or_else(|| {
                        let source = Source::read(&path).ok()?;
                        import::source_annotations(&source, password.as_ref()).map(Arc::new)
                    })
            }
        });
        self.preview.annotation_read = Some(cx.spawn_in(window, async move |this, cx| {
            let annotations = read.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.preview.source.as_ref() != Some(&path) {
                    return;
                }
                let Some(annotations) = annotations else {
                    // No rail can show them, so the page draws them
                    // itself: load it again with its own drawing.
                    if let Some(task) = this.preview.annotation_read.take() {
                        task.detach();
                    }
                    this.preview.unread_annotations = Some((path.clone(), read_with));
                    // Again with the password it was read with, so a typed
                    // one still meets the page.
                    match reopen_with {
                        Some(password) => {
                            let trial = this.preview.trial.is_some();
                            this.open_locked_pdf(path, password, trial, window, cx);
                        }
                        None => this.open_pdf(path, window, cx),
                    }
                    return;
                };
                // Read after all: the marker of an earlier failed read goes.
                if this
                    .preview
                    .unread_annotations
                    .as_ref()
                    .is_some_and(|(unread, _)| *unread == path)
                {
                    this.preview.unread_annotations = None;
                }
                this.preview.annotations = Some((path, annotations));
                let (theme, region) = (this.theme.clone(), this.comments_region.clone());
                if this.preview.attach_pdf_comments(theme, region, window, cx) {
                    this.source_display_changed(window, cx);
                }
                cx.notify();
            });
        }));
    }

    pub(crate) fn open_docx(
        &mut self,
        path: PathBuf,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let generation = self.begin_preview(path.clone());
        let cancel = Arc::new(AtomicBool::new(false));
        self.preview.cancel = Some(cancel.clone());
        self.preview.queued = true;
        cx.emit(workspace::TabEvent::Docx(workspace::DocxEvent::Queue {
            path,
            generation,
            cancel,
        }));
        cx.notify();
    }

    pub(crate) fn run_docx(
        &mut self,
        path: PathBuf,
        generation: u64,
        cancel: Arc<AtomicBool>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.preview.queued = false;
        let options = docx_preview::RenderOptions {
            show_hidden_text: self.source_display().hidden_text,
        };
        let known = self.preview.imported_comments(&path);
        let unlocked = self.unlocked_source(&path);
        let task = cx.background_executor().spawn(async move {
            let (comments, held) = known.and_then(ImportedComments::current).unzip();
            let source = match held
                .flatten()
                .or_else(|| unlocked.filter(Source::is_current))
            {
                Some(source) => source,
                None => docx_preview::read_source(&path)?,
            };
            // A reopened locked DOCX: the Original asks for its password.
            if source.locked() {
                return Ok(DocxJob::Locked);
            }
            // Every DOCX renders in memory (#1024 decision 3). Headless UI
            // tests cannot launch the test harness as a worker.
            if cfg!(test) {
                docx_preview::render_in_process(
                    &source,
                    cancel,
                    read_comment_marks,
                    options,
                    comments,
                )
            } else {
                docx_preview::render_with_cancel(&source, cancel, options, comments)
            }
            .map(DocxJob::Rendered)
        });
        let task = cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            // The worker is free before this preview loads, as the window
            // learns it first.
            let _ = this.update(cx, |_, cx| {
                cx.emit(workspace::TabEvent::Docx(workspace::DocxEvent::Finished {
                    generation,
                }))
            });
            let _ = this.update_in(cx, |this, window, cx| {
                if !this.preview.is_current(generation) {
                    return;
                }
                match result {
                    Ok(DocxJob::Rendered(preview)) => {
                        let path = this.preview.source.clone().unwrap_or_default();
                        this.load_docx(path, preview, window, cx)
                    }
                    // The tab unlocked the file while this job ran (the
                    // conversion card answered first): render its bytes.
                    Ok(DocxJob::Locked)
                        if let Some(path) = this.preview.source.clone()
                            && this.unlocked_source(&path).is_some() =>
                    {
                        this.open_docx(path, window, cx);
                    }
                    Ok(DocxJob::Locked) => {
                        this.preview.ask_password(generation, window, cx);
                    }
                    Err(error) => {
                        this.preview.fail(
                            generation,
                            docx_message(&error).into(),
                            error.retryable(),
                        );
                    }
                }
                cx.notify();
            });
            Background::Docx { generation }
        });
        self.keep_background(task);
        cx.notify();
    }

    /// The tab's unlocked bytes of the locked file at `path`: a reload or a
    /// redraw of its preview renders these in memory, never asking again
    /// (#1024 decision 6).
    pub(crate) fn unlocked_source(&self, path: &Path) -> Option<Source> {
        let unlock = self.import.unlock()?;
        match unlock {
            import::Unlock::Unlocked(source) if source.path == path => Some(source.clone()),
            _ => None,
        }
    }

    /// Unlock on the Original's card: the field's text opens the locked
    /// DOCX in memory, off the main thread, and is wiped from the field.
    /// What it unlocks becomes the tab's unlock, which the rendering, its
    /// reloads and every later conversion take.
    pub(crate) fn unlock_original(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // While a password is being tried, the field keeps what was typed.
        if !matches!(
            self.preview.password,
            Some(OriginalPassword::Asking | OriginalPassword::Wrong)
        ) || self.lifecycle.prompting()
        {
            return;
        }
        let password = self
            .original_password_field
            .update(cx, |field, cx| field.take_secret(cx));
        if password.is_empty() {
            return;
        }
        let password = import::Password::from(password);
        // A locked PDF: its page opens with the password, in memory.
        if self.preview.pdf_source
            && let Some(path) = self.preview.source.clone()
        {
            self.unlock_original_pdf(path, password, window, cx);
            return;
        }
        let Some((generation, path)) = self.preview.begin_unlock() else {
            return;
        };
        let task = cx.background_executor().spawn({
            let path = path.clone();
            async move {
                let source = docx_preview::read_source(&path).map_err(|error| {
                    UnlockFailure::Message(docx_message(&error).into(), error.retryable())
                })?;
                source.unlock(Some(&password)).map_err(|error| match error {
                    import::ImportError::PasswordRequired | import::ImportError::WrongPassword => {
                        UnlockFailure::Wrong
                    }
                    import::ImportError::EncryptionUnsupported(scheme) => {
                        UnlockFailure::Message(text::encryption_unsupported(scheme), false)
                    }
                    error => UnlockFailure::Message(error.to_string(), false),
                })
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = task.await;
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(source) => {
                        if this.preview.generation != generation
                            || this.preview.source.as_ref() != Some(&path)
                        {
                            return;
                        }
                        if source.unlocked() {
                            this.import.keep_unlock(import::Unlock::Unlocked(source));
                        }
                        this.open_docx(path, window, cx);
                    }
                    Err(failure) => {
                        if this.preview.unlock_failed(generation, failure)
                            && this.preview.password == Some(OriginalPassword::Wrong)
                        {
                            this.focus_original_card = true;
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub(crate) fn retry_preview(
        &mut self,
        _: &RetryPreview,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.preview.retryable
            && let Some(path) = self.preview.source.clone()
        {
            self.open_path(path, window, cx);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A photo `width` by `height`, white, with a black block in its stored
    /// top-left corner and a grey one in its stored top-right, saved as a
    /// JPEG carrying EXIF `orientation` and nothing else.
    pub(crate) fn marked_photo(orientation: u16) -> Vec<u8> {
        let image = image::RgbImage::from_fn(40, 20, |x, y| {
            image::Rgb(match (x, y) {
                (0..10, 0..10) => [0, 0, 0],
                (30..40, 0..10) => [128, 128, 128],
                _ => [255, 255, 255],
            })
        });
        let mut jpeg = Vec::new();
        image::DynamicImage::ImageRgb8(image)
            .write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(
                &mut jpeg, 95,
            ))
            .unwrap();
        let mut exif = b"Exif\x00\x00II*\x00\x08\x00\x00\x00\x01\x00".to_vec();
        exif.extend_from_slice(&0x0112u16.to_le_bytes());
        exif.extend_from_slice(&3u16.to_le_bytes());
        exif.extend_from_slice(&1u32.to_le_bytes());
        exif.extend_from_slice(&u32::from(orientation).to_le_bytes());
        exif.extend_from_slice(&0u32.to_le_bytes());
        let mut segment = vec![0xff, 0xe1];
        segment.extend_from_slice(&u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
        segment.extend_from_slice(&exif);
        [&jpeg[..2], &segment, &jpeg[2..]].concat()
    }

    /// Importing a locked PDF and drawing its Original (#1024): what
    /// `a_locked_pdf_leaves_the_temporary_folder_empty` runs in a process
    /// of its own, whose temporary folder is an empty one.
    #[test]
    #[ignore = "run by a_locked_pdf_leaves_the_temporary_folder_empty"]
    fn import_and_draw_a_locked_pdf() {
        let path = PathBuf::from(std::env::var_os("MDOC_LOCKED_PDF").expect("the parent's file"));
        let password = import::Password::new("Petrov-2026".into());
        let mut unlock = Some(import::Unlock::Password {
            path: path.clone(),
            password: password.clone(),
        });
        let imported =
            import::prepare_unlocking(&path, &mut unlock, None, true, &AtomicBool::new(false))
                .unwrap();
        assert!(imported.markdown.contains("agreement"));
        assert!(!imported.annotations.is_empty());
        let source = Source::read(&path).unwrap();
        assert!(import::source_annotations(&source, Some(&password)).is_some());
        let bytes: gpui_pdf::PdfData = Arc::new(source.shared_bytes()).into();
        let doc = gpui_pdf::parse_with_password(bytes, Some(password.expose())).unwrap();
        for page in 0..gpui_pdf::page_dims(&doc).len() {
            gpui_pdf::page_luma(&doc, page, 1.0).unwrap();
        }
    }

    /// Nothing imported, decrypted or rendered from a locked PDF reaches
    /// disk (#1024): with its temporary folder pointed at an empty one, a
    /// process imports the PDF with its password, reads its annotations and
    /// draws every page of its Original from memory, and leaves the folder
    /// empty.
    #[test]
    fn a_locked_pdf_leaves_the_temporary_folder_empty() {
        let dir = tempfile::tempdir().unwrap();
        let temporary = dir.path().join("temporary");
        std::fs::create_dir(&temporary).unwrap();
        let documents = dir.path().join("documents");
        std::fs::create_dir(&documents).unwrap();
        let path = documents.join("locked.pdf");
        std::fs::copy(
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../tests/fixtures/pdf-source/comments-aes256.pdf"),
            &path,
        )
        .unwrap();
        let child = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "document::preview::tests::import_and_draw_a_locked_pdf",
                "--exact",
                "--ignored",
                "--test-threads=1",
            ])
            .env("MDOC_LOCKED_PDF", &path)
            .env("TMP", &temporary)
            .env("TEMP", &temporary)
            .env("TMPDIR", &temporary)
            .output()
            .unwrap();
        let output = String::from_utf8_lossy(&child.stdout);
        // It ran, and passed: a renamed test would run nothing and succeed.
        assert!(
            child.status.success() && output.contains("test result: ok. 1 passed"),
            "{output}{}",
            String::from_utf8_lossy(&child.stderr)
        );
        assert_eq!(std::fs::read_dir(&temporary).unwrap().count(), 0);
        assert_eq!(std::fs::read_dir(&documents).unwrap().count(), 1);
    }
}
