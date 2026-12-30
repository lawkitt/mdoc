//! The round trip to an AI app and back: Copy for AI, which adds a
//! placeholder notice, with its refusal and its step; Paste AI Response,
//! which saves the reply to the Vault and shows it restored on its Reply
//! page (`workspace::replies`); and Pseudonymize and Restore Clipboard.
use super::text;
use crate::{
    document::{DocumentView, Inspector},
    review::refusal::{Readiness, Refusal, Step},
    review::{CopyForAi, shown::Kind},
    workspace::{PasteAiResponse, PseudonymizeClipboard, RestoreClipboard},
};
use gpui::{App, Context, Window};
use mdoc_session::{
    open::{NotReady, read_as_reply},
    text::RestoredReply,
};
use mdoc_vault::{Owner, SharedFrom, VaultError};

/// Unresolved-token annotations: bit 62 plus the token's start offset.
pub(crate) const UNRESOLVED_ID: u64 = 1 << 62;

/// How long the Pseudonymize Clipboard result stays on the document.
pub(crate) const CLIPBOARD_NOTICE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(8);

/// The result of Pseudonymize Clipboard. It is transient (issue #181): it
/// times out, and goes sooner when dismissed, when the document is edited
/// or when a copy replaces the clipboard it describes.
#[derive(Default)]
pub(crate) struct ClipboardNotice {
    text: Option<String>,
    /// Dropping the task cancels the timeout.
    timeout: Option<gpui::Task<()>>,
}

impl ClipboardNotice {
    pub(crate) fn text(&self) -> Option<&str> {
        self.text.as_deref()
    }
    pub(crate) fn clear(&mut self) {
        self.text = None;
        self.timeout = None;
    }
}

impl DocumentView {
    /// Applied aliases are in the text, so Copy for AI and Paste AI Response apply.
    pub(crate) fn has_applied_aliases(&self) -> bool {
        // A forgotten name's occurrences stay replaced, but restore nothing.
        (self.pii.shown.all(Kind::Replaced)).any(|place| place.words.is_some())
    }
    /// Whose names it reads: its Project's, or its own. None before the Vault
    /// has it.
    pub(crate) fn names_owner(&self) -> Option<Owner> {
        let open = &self.pii.open;
        Some(match open.project() {
            Some(project) => Owner::Project(project.to_owned()),
            None => Owner::Document(open.id()?.to_owned()),
        })
    }
    fn knows_a_name(&self) -> bool {
        self.pii.open.names().iter().next().is_some()
    }
    /// Copy for AI (the header, the menu, the shortcut): the window
    /// asks [`Self::hand_out`] once nothing is looked for any more. Copy
    /// Markdown stays the deliberate raw copy.
    pub(crate) fn copy_for_ai(&mut self, _: &CopyForAi, _: &mut Window, cx: &mut Context<Self>) {
        if !self.can_copy_markdown() {
            return;
        }
        // Edited text is scanned before anything leaves; the copy waits.
        self.scan_edits_now(cx);
        cx.emit(crate::workspace::TabEvent::CopyForAi);
    }
    /// The outbound check passed: `text` is what leaves.
    pub(crate) fn copy_checked_for_ai(&mut self, text: String, cx: &mut Context<Self>) {
        crate::app::clipboard::write(cx, gpui::ClipboardItem::new_string(text));
        self.copy_refusal = None;
        self.copied_for_ai = true;
        self.show_copy_feedback(cx);
    }
    /// It may not leave: nothing is copied, and the "Not copied" notice says
    /// why, with the step that resolves it.
    pub(crate) fn copy_for_ai_refused(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        self.copy_refusal = Some(refusal);
        self.copied_for_ai = false;
        cx.notify();
    }
    /// Why it may not leave, as [`Why`](mdoc_session::open::Why) says.
    pub(crate) fn refusal(&mut self, why: &mdoc_session::open::Why) -> Refusal {
        match self.pii.open.not_ready(why) {
            Some(why) => self.refusal_of(why),
            None => Refusal::Failed(self.why_not(why)),
        }
    }
    pub(crate) fn refusal_of(&self, why: NotReady) -> Refusal {
        if why == NotReady::NotScanned && self.pii.scanning() {
            return Refusal::Checking;
        }
        let title = match &why {
            NotReady::Unreadable { id } => self.title_of(id),
            _ => None,
        };
        Refusal::NotReady { why, title }
    }
    fn refusal_now(&self) -> Option<Refusal> {
        match self.pii.shown.readiness.clone() {
            Readiness::Ready => None,
            Readiness::Checking => Some(Refusal::Checking),
            Readiness::Not(why) => Some(self.refusal_of(why)),
        }
    }
    /// What the document asks about now shows, also in a notice that offers
    /// a step: one that is done no longer resolves anything.
    pub(super) fn show_asked(&mut self) {
        self.pii.show();
        let step = self.copy_refusal.as_ref().and_then(Refusal::step);
        let readiness = &self.pii.shown.readiness;
        if step.is_some() && *readiness != Readiness::Checking && readiness.step() != step {
            self.copy_refusal = self.refusal_now();
        }
    }
    /// The step Copy for AI needs first. `None` when it copies (the Vault's
    /// check still decides) or can't run yet.
    pub(crate) fn copy_step(&self, cx: &App) -> Option<Step> {
        if !self.can_copy_markdown()
            || self.lifecycle.source_only()
            || self.pii.scanning()
            || self.editor.read(cx).text().trim().is_empty()
        {
            return None;
        }
        self.pii.shown.readiness.step()
    }
    /// Run a refusal's step. "Replace N and copy" replaces the pending names
    /// as Apply does, then asks Copy for AI, whose check decides what
    /// leaves; "Review" opens the review at its first proposal; "Find names"
    /// scans as Pseudonymize does. Returns whether the step found what it
    /// shows: one still being read may be asked again.
    pub(crate) fn run_copy_step(
        &mut self,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.copy_refusal = None;
        let shown = match step {
            // A button drawn for another count (a notice shown before more
            // names were marked) replaces nothing: it shows the count now.
            Step::ReplaceAndCopy(_) if self.pii.shown.readiness.step() != Some(step) => {
                self.copy_refusal = self.refusal_now();
                true
            }
            Step::ReplaceAndCopy(_) => {
                self.pii.reviewing = true;
                // Where that was not done, the panel says why.
                if self.replace_all(window, cx) {
                    self.copy_for_ai(&CopyForAi, window, cx);
                }
                true
            }
            Step::Review => {
                self.show_review(window, cx);
                self.select_first_proposal(window, cx) || self.select_first_kept(window, cx)
            }
            Step::FindNames => {
                // Aliases a reopened document relinks as applied are no scan.
                if !self.pii.scanning() {
                    self.start_pii_scan(cx);
                }
                self.show_review(window, cx);
                true
            }
        };
        cx.notify();
        shown
    }
    /// Open the popup on the earliest mention of a known name kept as
    /// written: Replace or Not a name is its way out (a Keep refuses).
    /// Returns whether there was one.
    fn select_first_kept(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.pii.reviewing = true;
        let Some((id, start)) =
            (self.pii.shown.all(Kind::Kept).next()).map(|place| (place.id, place.range.start))
        else {
            return false;
        };
        self.editor
            .update(cx, |editor, cx| editor.set_cursor(start, cx));
        self.activate_annotation(id, window, cx);
        self.active_is_kept()
    }
    /// The Inspector open on Review.
    fn show_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.inspector = Inspector::Review;
        self.show_replacements_panel(window, cx);
    }
    /// Replace the clipboard text with this tab's aliases:
    /// the Project's names, or the tab's own mapping. Exact known names only.
    pub(crate) fn pseudonymize_clipboard(
        &mut self,
        _: &PseudonymizeClipboard,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.show_clipboard_notice(text::CLIPBOARD_HAS_NO_TEXT.into(), cx);
            return;
        };
        let replaced = self.replaced_names(&text);
        let source = self.names_source();
        let notice = match replaced {
            Ok((_, 0)) if !self.knows_a_name() => {
                cx.emit(crate::workspace::TabEvent::Project(
                    crate::workspace::ProjectEvent::MappingMissing,
                ));
                text::NO_NAMES_TO_REPLACE.into()
            }
            Ok((replaced, count)) => {
                if count > 0 {
                    crate::app::clipboard::write(cx, gpui::ClipboardItem::new_string(replaced));
                }
                text::pseudonymized_clipboard(count, &source)
            }
            Err(error) => text::clipboard_refused(&error, &source, |id| self.title_of(id)),
        };
        self.show_clipboard_notice(notice, cx);
    }
    /// `text` with the names it knows replaced, recorded as it leaves, and how
    /// many there were.
    pub(crate) fn replaced_names(&self, text: &str) -> Result<(String, usize), VaultError> {
        match (&self.pii.vault, self.names_owner()) {
            (Some(vault), Some(owner)) => {
                vault.let_out_clipboard(&owner, text, mdoc_detect::role_words(text))
            }
            _ => Ok((text.to_owned(), 0)),
        }
    }
    fn names_source(&self) -> String {
        self.project.link().map_or_else(
            || crate::i18n::t(text::THIS_DOCUMENT).to_string(),
            |l| format!("“{}”", l.name),
        )
    }
    /// Edit › Restore Clipboard: the shelf's Restore with this
    /// tab's names, its Project's or its live mapping's.
    pub(crate) fn restore_clipboard(
        &mut self,
        _: &RestoreClipboard,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.knows_a_name() {
            self.show_clipboard_notice(text::NO_NAMES_TO_RESTORE.into(), cx);
            cx.emit(crate::workspace::TabEvent::Project(
                crate::workspace::ProjectEvent::MappingMissing,
            ));
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.show_clipboard_notice(text::CLIPBOARD_HAS_NO_TEXT.into(), cx);
            return;
        };
        cx.emit(crate::workspace::TabEvent::Reply(
            crate::workspace::ReplyEvent::Clipboard(text),
        ));
    }
    /// `text`, the clipboard's, with its names restored; `stored`: whether what
    /// waited in the documents that say them could be stored.
    pub(crate) fn restore_in_clipboard(
        &mut self,
        text: &str,
        stored: Result<(), String>,
        cx: &mut Context<Self>,
    ) {
        let source = self.names_source();
        let stored = stored.map_err(|why| std::io::Error::other(why).into());
        let restored = match stored.and_then(|()| self.read_as_reply(text)) {
            Ok(restored) => restored,
            Err(error) => {
                let why = text::clipboard_refused(&error, &source, |id| self.title_of(id));
                return self.show_clipboard_notice(why, cx);
            }
        };
        if restored.text != text {
            crate::app::clipboard::write(
                cx,
                crate::review::restored_clipboard::item(restored.text.clone()),
            );
        }
        let (values, unread) = (restored.values as usize, restored.unrecognised as usize);
        let notice = text::restored_clipboard(values, unread, &source);
        self.show_clipboard_notice(notice, cx);
    }
    /// `text` read as a reply to this document is: by the copies that left.
    pub(crate) fn read_as_reply(&self, text: &str) -> Result<RestoredReply, VaultError> {
        let (Some(vault), Some(id)) = (&self.pii.vault, self.pii.open.id()) else {
            return Err(VaultError::InvalidId);
        };
        read_as_reply(vault, &SharedFrom::Document(id.to_owned()), text)
    }
    /// Show `text` as the clipboard notice; showing another restarts the timeout.
    fn show_clipboard_notice(&mut self, text: String, cx: &mut Context<Self>) {
        self.clipboard_notice.text = Some(text);
        self.clipboard_notice.timeout = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(CLIPBOARD_NOTICE_TIMEOUT)
                .await;
            let _ = this.update(cx, |this, cx| {
                this.clipboard_notice.clear();
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(crate) fn paste_ai_response(
        &mut self,
        _: &PasteAiResponse,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The reply comes from the menu bar, ⌥⇧⌘V, the More menu or Home's
        // Restore AI reply, each with its own name, so the error names none.
        if !self.can_copy_markdown()
            || !self.has_identities_to_restore(text::RESTORING_AN_AI_REPLY, cx)
        {
            return;
        }
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        if text.trim().is_empty() {
            self.error = Some(text::CLIPBOARD_HAS_NO_REPLY.into());
            cx.notify();
            return;
        }
        // Saved to the Vault, then shown on its Reply page.
        cx.emit(crate::workspace::TabEvent::Reply(
            crate::workspace::ReplyEvent::Pasted(text),
        ));
    }
    /// Restoring needs identities: without any, `action` explains why and
    /// a locked Vault gets its banner. Returns whether there are some.
    pub(crate) fn has_identities_to_restore(
        &mut self,
        action: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.knows_a_name() {
            return true;
        }
        self.error = Some(text::needs_aliases(action));
        cx.emit(crate::workspace::TabEvent::Project(
            crate::workspace::ProjectEvent::MappingMissing,
        ));
        cx.notify();
        false
    }
}
