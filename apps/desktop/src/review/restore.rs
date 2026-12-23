//! The round trip to an AI app and back: Copy for AI, which adds a
//! placeholder notice, with its refusal and its step; Paste AI Response,
//! which saves the reply to the Vault and shows it restored on its Reply
//! page (`workspace::replies`); and Pseudonymize and Restore Clipboard.
use super::text;
use crate::{
    document::{DocumentView, Inspector},
    review::refusal::{Refusal, Step},
    review::{CopyForAi, KEPT_ID, PiiApplyAll},
    shelf::Readiness,
    workspace::{PasteAiResponse, PseudonymizeClipboard, RestoreClipboard},
};
use gpui::{App, Context, Window};
use mdoc_pii::{
    restore::{Pending, Restorable, RestoreMap},
    view::as_read,
};
use mdoc_session::leaving::{ClipboardRefused, InTextCause, WrittenOutRemedy};
use std::sync::Arc;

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
        let review = &self.pii.review;
        (review.applied().iter()).any(|applied| review.identity(applied.step.identity).is_some())
    }
    /// Its door's names, the tab's Project's or its own: what Restore and
    /// Pseudonymize Clipboard use.
    pub(crate) fn door_names(&self) -> Restorable {
        Restorable {
            names: self.pii.review.names().names(),
            pending: Vec::new(),
        }
    }
    /// Every name the tab knows: its door's and every variant, pending and
    /// kept ones included, but not a mark taken back (#1451), nor a wording
    /// marked Not a name here. Any of them left in the text keeps the tab
    /// from being ready.
    pub(crate) fn known_identities(&self) -> Restorable {
        let review = &self.pii.review;
        let off = self.not_names();
        let mut names = review.names().names();
        for name in &mut names {
            let id = name.id.clone();
            name.wordings.retain(|(_, wording)| !off(&id, wording));
        }
        let pending = (review.known_variants())
            .filter(|variant| {
                let key = review.identity(variant.identity).map(|i| i.key.as_str());
                !key.is_some_and(|key| off(key, &variant.original))
            })
            .map(|variant| Pending {
                alias: variant.replacement.clone(),
                category: variant.category,
                wording: variant.original.clone(),
            })
            .collect();
        Restorable { names, pending }
    }
    /// Pending mentions as readiness counts them: a wording marked Not a
    /// name here is excused.
    pub(crate) fn pending(&self) -> usize {
        let review = &self.pii.review;
        let off = self.not_names();
        (review.variants().iter())
            .filter(|variant| {
                let key = review.identity(variant.identity).map(|i| i.key.as_str());
                !key.is_some_and(|key| off(key, &variant.original))
            })
            .map(|variant| variant.mentions.len())
            .sum()
    }
    /// Whether a name's wording is one this document took off as Not a
    /// name, by the name's group and the wording.
    fn not_names(&self) -> impl Fn(&str, &str) -> bool {
        let review = &self.pii.review;
        let door = review.names();
        let group = {
            let door = door.clone();
            move |key: &str| door.shown(key).map(|root| root.id)
        };
        // Not a name is the document's own mark: its wording is not
        // counted, whatever other documents do (names-saved.md).
        let marked: Vec<(String, Arc<str>)> = (review.not_a_name_pairs().into_iter())
            .filter_map(|(key, wording)| Some((group(&key)?, Arc::from(as_read(&wording)))))
            .collect();
        move |key: &str, wording: &str| {
            !marked.is_empty()
                && group(key).is_some_and(|shown| {
                    (marked.iter()).any(|(g, w)| *g == shown && **w == *as_read(wording))
                })
        }
    }
    /// How many known names the text still holds as written, less its
    /// Not a name marks and, while Unfiled, its Keeps (#1429), as the Vault
    /// excuses them: what the Share tab's step and status say before the
    /// Vault's outbound check, which decides.
    pub(crate) fn names_not_replaced(&self, cx: &App) -> usize {
        let review = &self.pii.review;
        let mut excused = review.not_a_name_ranges();
        if self.project.link().is_none() {
            excused.extend(review.kept_mentions().into_iter().map(|(range, ..)| range));
        }
        // Its replaced occurrences hold aliases: a lone word is never read
        // in one, nor anywhere else by an alias's spelling (#1958); a
        // wording one covers in part counts (#1955, decision 11).
        let marks = mdoc_pii::restore::Marks {
            replaced: (review.applied().iter())
                .map(|applied| (applied.range.clone(), applied.step.original()))
                .collect(),
            excused,
        };
        let names = RestoreMap::from_restorable(self.known_identities());
        mdoc_pii::restore::unmarked(self.editor.read(cx).text(), &names, &marks)
    }
    /// Whether the review shows nothing to act on: no proposal and no Keep.
    pub(crate) fn shows_nothing(&self) -> bool {
        self.pii.review.remaining() == 0 && self.kept_entries().is_empty()
    }
    /// The current text after the placeholder note: what Copy for AI, the
    /// shelf and a drag hand out once the Vault's check of it passes.
    #[cfg(test)]
    pub(crate) fn text_for_ai(&self, cx: &App) -> String {
        let aliases = self
            .pii
            .review
            .applied()
            .iter()
            .map(|applied| applied.step.after.as_ref());
        mdoc_pii::handoff::for_ai(self.editor.read(cx).text(), aliases)
    }
    /// Copy for AI (the Share tab, the menu, the shortcut): the window
    /// checks the text as the shelf does, against the names its Project
    /// holds now, and copies only what the Vault's outbound check passes
    /// (#1091 Decision 19). Copy Markdown stays the deliberate raw copy.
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
        self.copied_reply = false;
        self.show_copy_feedback(cx);
    }
    /// The outbound check refused it: nothing is copied, and the "Not
    /// copied" notice says why, with the step that resolves it.
    pub(crate) fn copy_for_ai_refused(&mut self, refusal: Refusal, cx: &mut Context<Self>) {
        // Replacing again would change nothing: the words to change instead.
        let left = match refusal.step {
            Some(Step::ReplaceAndCopy(_)) => self.only_run_on_left(cx),
            _ => None,
        };
        self.copy_refusal = Some(refusal.naming(left));
        self.copied_for_ai = false;
        cx.notify();
    }
    /// The words to change when Replace can take none of the proposals
    /// left, because an alias would run on into the text after one.
    fn only_run_on_left(&self, cx: &App) -> Option<WrittenOutRemedy> {
        let (review, text) = (&self.pii.review, self.editor.read(cx).text());
        let wording = review.run_on(text, |_| true)?.to_owned();
        let plans = review.pending_plans(text, &Default::default());
        let cause = InTextCause::RunsOn;
        (plans.is_ok_and(|plans| plans.is_empty()))
            .then_some(WrittenOutRemedy::EditText { wording, cause })
    }
    /// The step Copy for AI would need first, as the Share tab's button
    /// shows it before the click; `None` when it copies (the Vault's check
    /// still decides) or can't run yet.
    pub(crate) fn copy_step(&self, cx: &App) -> Option<Step> {
        if !self.can_copy_markdown()
            || self.lifecycle.source_only()
            || self.pii.scanning()
            || self.editor.read(cx).text().trim().is_empty()
        {
            return None;
        }
        let review = &self.pii.review;
        // An applied alias alone, such as a mark by hand, is no scan: find
        // names before replacing any (#1821).
        let scanned = self.names_looked_for();
        if review.remaining() > 0 {
            return Some(match scanned {
                // Only a doubt is left: replacing can't settle it, so the
                // step opens it (#1891 item 7).
                true if self.only_uncertain_left() => Step::Review,
                // The copy itself says which words to change.
                true if self.only_run_on_left(cx).is_some() => return None,
                true => Step::ReplaceAndCopy(review.remaining()),
                false => Step::FindNames,
            });
        }
        if review.applied().is_empty() {
            // Every proposal kept as written: nothing to replace, nothing to
            // find (Vault & Projects item 39).
            // Scanned with nothing found, it may leave as it is.
            return (review.known_variants().next().is_none() && !scanned)
                .then_some(Step::FindNames);
        }
        if !scanned {
            return Some(Step::FindNames);
        }
        (self.names_not_replaced(cx) > 0).then_some(Step::Review)
    }
    /// Why Copy for AI refuses a tab the shelf reads no row of: no applied
    /// alias, or names never looked for (#1821).
    pub(crate) fn no_alias_refusal(&self) -> Refusal {
        if self.pii.scanning() {
            return Refusal::of(Readiness::Checking, true, false);
        }
        let review = &self.pii.review;
        let unscanned = review.remaining() > 0 || !review.applied().is_empty();
        if unscanned && !self.names_looked_for() {
            return Refusal::of(Readiness::NotReviewed, false, false);
        }
        Refusal::nothing_applied(review.remaining(), review.known_variants().next().is_some())
    }
    /// Run a refusal's step. "Replace N and copy" replaces the pending names
    /// as Apply does, then asks Copy for AI, whose check decides what
    /// leaves; "Review" opens the review at its first proposal; "Find names"
    /// scans as Pseudonymize does. Returns whether the step found what it
    /// shows: "Review" with no proposal yet (a document still loading its
    /// Project's names) may be asked again.
    pub(crate) fn run_copy_step(
        &mut self,
        step: Step,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        self.copy_refusal = None;
        // Only a doubt is left, whatever the notice's step says: open its
        // card in Text, and copy nothing until it is settled (#1891 item 7).
        if self.only_uncertain_left() && matches!(step, Step::ReplaceAndCopy(_) | Step::Review) {
            self.review_first_pending(window, cx);
            return true;
        }
        let shown = match step {
            // A button drawn for another count (a notice shown before more
            // names were marked) replaces nothing: it shows the count now.
            Step::ReplaceAndCopy(shown) if shown != self.pii.review.remaining() => {
                let pending = self.pii.review.remaining();
                self.copy_refusal =
                    Some(Refusal::of(Readiness::LeftToReview(pending), true, false));
                true
            }
            Step::ReplaceAndCopy(_) => {
                self.pii.reviewing = true;
                self.apply_all_pii(&PiiApplyAll, window, cx);
                self.copy_for_ai(&CopyForAi, window, cx);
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
        let Some(start) = (self.kept_entries().into_iter())
            .filter(|(_, _, identity)| identity.is_some())
            .map(|(range, _, _)| range.start)
            .min()
        else {
            return false;
        };
        self.editor
            .update(cx, |editor, cx| editor.set_cursor(start, cx));
        self.activate_annotation(KEPT_ID | start as u64, window, cx);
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
        let names = self.door_names();
        if !knows_a_wording(&names.names) {
            self.show_clipboard_notice(text::NO_NAMES_TO_REPLACE.into(), cx);
            cx.emit(crate::workspace::TabEvent::Project(
                crate::workspace::ProjectEvent::MappingMissing,
            ));
            return;
        }
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else {
            self.show_clipboard_notice(text::CLIPBOARD_HAS_NO_TEXT.into(), cx);
            return;
        };
        // The window runs the exit: the Vault's for a saved document.
        cx.emit(crate::workspace::TabEvent::ReplaceClipboard(text));
    }
    /// Replace Known Names in Clipboard for a document not saved yet: over
    /// its own table, the record kept for its first save. `None` when it
    /// has no table of its own.
    pub(crate) fn replace_clipboard_unsaved(
        &mut self,
        text: &str,
    ) -> Option<Result<mdoc_vault::exits::Replaced, usize>> {
        let table = self.pii.memory_names()?.table();
        let placed = self.pii.review.placed_aliases();
        let exits = &mut self.pii.unsaved_exits;
        Some(exits.replace_clipboard(&table, text, &placed))
    }
    /// `text` left a document not saved yet as it is: the aliases it
    /// carried over its table in memory, kept for its first save.
    pub(crate) fn keep_left(&mut self, text: &str) {
        if let Some(names) = self.pii.memory_names() {
            let placed = self.pii.review.placed_aliases();
            let exits = &mut self.pii.unsaved_exits;
            // In no Project: a document is filed once it is saved.
            let left = exits.read(None, &names.table(), text, &placed);
            exits.keep(left);
        }
    }
    /// What came of Replace Known Names in Clipboard: the text written, or
    /// why nothing was (#1955 Q3).
    pub(crate) fn clipboard_replaced(
        &mut self,
        replaced: Result<(String, usize), ClipboardRefused>,
        cx: &mut Context<Self>,
    ) {
        let source = self.project.link().map_or_else(
            || crate::i18n::t(text::THIS_DOCUMENT).to_string(),
            |l| format!("“{}”", l.name),
        );
        let notice = match replaced {
            Ok((replaced, count)) => {
                if count > 0 {
                    crate::app::clipboard::write(cx, gpui::ClipboardItem::new_string(replaced));
                }
                text::pseudonymized_clipboard(count, &source)
            }
            Err(ClipboardRefused::Left(left)) => text::clipboard_left_names(left, &source),
            Err(ClipboardRefused::Unrecorded) => text::CLIPBOARD_NOT_RECORDED.into(),
        };
        self.show_clipboard_notice(notice, cx);
    }
    /// Edit › Restore Clipboard: the shelf's Restore with this
    /// tab's names, its Project's or its live mapping's.
    pub(crate) fn restore_clipboard(
        &mut self,
        _: &RestoreClipboard,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let names = self.door_names();
        if !knows_a_wording(&names.names) {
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
        // The window reads it as a reply to this document (correction 6).
        cx.emit(crate::workspace::TabEvent::RestoreClipboard(text));
    }
    /// What came of Restore Clipboard over the clipboard's `text`.
    pub(crate) fn clipboard_restored(
        &mut self,
        text: &str,
        restored: mdoc_pii::restore::RestoredText,
        cx: &mut Context<Self>,
    ) {
        let restored = crate::shelf::ClipboardRestore::of(restored);
        if restored.text != text {
            crate::app::clipboard::write(
                cx,
                crate::review::restored_clipboard::item(restored.text.clone()),
            );
        }
        let source = self.project.link().map_or_else(
            || crate::i18n::t(text::THIS_DOCUMENT).to_string(),
            |l| format!("“{}”", l.name),
        );
        let notice = text::restored_clipboard(restored.restored, restored.unrecognised, &source);
        self.show_clipboard_notice(notice, cx);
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
        if knows_a_wording(&self.pii.review.names().names()) {
            return true;
        }
        self.error = Some(text::needs_aliases(action));
        cx.emit(crate::workspace::TabEvent::Project(
            crate::workspace::ProjectEvent::MappingMissing,
        ));
        cx.notify();
        false
    }

    /// Share's copy button: the step a refusal needs, or Copy for AI.
    pub(super) fn share_copy(
        &mut self,
        step: Option<Step>,
        copy_for_ai: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match step {
            Some(step) => cx.emit(crate::workspace::TabEvent::CopyStep(step)),
            None if copy_for_ai => self.copy_for_ai(&CopyForAi, window, cx),
            None => {}
        }
    }
}

/// Some name of `names` holds a wording: one a restore map takes.
pub(crate) fn knows_a_wording(names: &[mdoc_pii::names::NameView]) -> bool {
    names.iter().any(|name| !name.wordings.is_empty())
}
