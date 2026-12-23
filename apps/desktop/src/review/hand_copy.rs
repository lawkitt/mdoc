//! A selection the user copies by hand: the user's own copy, never
//! blocked, but recorded as an exit (`Workspace::record_left`). A copy
//! of the document's text, in Edit, Original, Pseudonymized or Side by
//! side, is marked as a restored reply's copy is (`crate::review::restored_clipboard`)
//! unless the core finds it clean (`mdoc_pii::Review::check_selection`):
//! the document was reviewed and that text has not changed since its scan,
//! nothing is pending in it, and no name the tab knows is written out in
//! it. ⌘C stays silent. When proposals are pending in it, the right-click
//! menu offers "Replace N and Copy" in Edit and the Pseudonymized column.
//!
//! A copy from the source pane is the original file's text: plain only when
//! nothing in it is uncertain and its words, read as the Markdown holds them,
//! are clean wherever they stand there, and the Markdown holds them as often
//! as the source does; a name the Markdown replaced can't be found there, so
//! it is marked. No "Replace N and Copy" there.
use super::text;
use crate::document::DocumentView;
use gpui::{App, ClipboardItem, Context, WeakEntity};
use mdoc_editor::CopyCheck;
use mdoc_pii::{
    decisions::{Decision, Mentions},
    restore::{Restorable, RestoreMap},
    selection::SelectionCheck,
};
use mdoc_session::leaving::InTextCause;
use std::ops::Range;

/// The text a copy is taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CopyFrom {
    /// The editor, as drawn: replaced names in their real wording.
    Editor,
    /// The editor's Markdown as written, aliases and all: Copy Markdown, and
    /// a selection's Copy as Markdown.
    Markdown,
    /// The Original column: the editor's text with its applied names restored.
    Original,
    /// The Pseudonymized column: the editor's text, read-only.
    Pseudonymized,
}

/// A copy not known to be clean.
fn marked() -> CopyCheck {
    CopyCheck {
        metadata: Some(crate::review::restored_clipboard::TAG.into()),
        action: None,
    }
}

/// Every copy from `editor`, which shows `from`'s text of `view`, is
/// checked as a hand copy; marked once the view is gone.
pub(crate) fn check_hand_copies(
    editor: &mut mdoc_editor::EditorState,
    view: WeakEntity<DocumentView>,
    from: CopyFrom,
) {
    editor.on_copy_check(move |text, range, written, cx| {
        // A copy is about to be written (or the menu offering one opens):
        // counted, so a late copy from the source pane drops itself.
        crate::app::clipboard::note_write();
        let from = match from {
            CopyFrom::Editor if written => CopyFrom::Markdown,
            from => from,
        };
        match view.upgrade() {
            Some(view) => view.read(cx).hand_copy_check(from, text, range, cx),
            None => marked(),
        }
    });
}

impl DocumentView {
    /// What a copy of `range` of `text`, the text `from` shows, carries:
    /// marked unless clean, and "Replace N and Copy" while N proposals are
    /// pending in it. Runs inside an editor's copy, so it reads the editor
    /// only for the compare columns, whose text is not the editor's own.
    pub(crate) fn hand_copy_check(
        &self,
        from: CopyFrom,
        text: &str,
        range: Range<usize>,
        cx: &App,
    ) -> CopyCheck {
        // Text draws replaced names in their real wording, and a hand copy
        // takes what is drawn: one holding a restored name is never clean.
        let drawn = from == CopyFrom::Editor
            && (self.name_spans(text).iter()).any(|s| {
                s.display.is_some() && s.range.start < range.end && range.start < s.range.end
            });
        let check = match from {
            CopyFrom::Editor | CopyFrom::Markdown => self.selection_check(text, range),
            CopyFrom::Pseudonymized if self.editor.read(cx).text() == text => {
                self.selection_check(text, range)
            }
            CopyFrom::Pseudonymized => None,
            CopyFrom::Original => {
                let editor = self.editor.read(cx);
                let now = (editor.revision(), self.pii.review.revision());
                // A restored name in it is written out: always marked.
                let Some(range) = (self.compare.as_ref())
                    .and_then(|state| state.original_in_editor(text, range, now))
                else {
                    return marked();
                };
                return match self.selection_check(editor.text(), range) {
                    Some(SelectionCheck::Clean) => CopyCheck::default(),
                    _ => marked(),
                };
            }
        };
        match check {
            Some(SelectionCheck::Clean) if !drawn => CopyCheck::default(),
            Some(SelectionCheck::NotClean(not)) if not.proposals > 0 && self.can_replace() => {
                CopyCheck {
                    action: Some(text::replace_and_copy_selection(not.proposals).into()),
                    ..marked()
                }
            }
            _ => marked(),
        }
    }

    /// What `range` of the editor's `text` holds; `None` while that can't
    /// be known (loading, or a scan running).
    fn selection_check(&self, text: &str, range: Range<usize>) -> Option<SelectionCheck> {
        if !self.lifecycle.ready() || self.pii.scanning() {
            return None;
        }
        let review = &self.pii.review;
        // Reviewed as the shelf reads a tab (`shelf_source::open_tab`), so
        // a Ready document copies clean.
        let reviewed = self.names_looked_for();
        let known = RestoreMap::from_restorable(self.known_identities());
        review.check_selection(text, range, reviewed, &known).ok()
    }

    /// The clipboard item for a copy from the source pane: plain only when
    /// nothing in it is uncertain, the review is settled (no scan, discovery
    /// or edit scan to come), it holds no name the tab knows (as written, or
    /// with spaces and line breaks read as one space), and every place its
    /// text stands in the current Markdown, as whole words with spaces
    /// collapsed, is clean, with as many places there as in the source's
    /// text (fewer: the copied one may have changed, and which one stands
    /// for it can't be told); else marked. Too many places to check read as
    /// not clean.
    pub(crate) fn source_copy_item(&self, copy: &gpui_pdf::SourceCopy, cx: &App) -> ClipboardItem {
        const MAX_PLACES: usize = 64;
        let text = self.editor.read(cx).text();
        let known = RestoreMap::from_restorable(flat_wordings_too(self.known_identities()));
        let clean = !copy.uncertain
            && self.review_settled()
            && !self.pii.review.edits_unscanned()
            && known.known_names(&copy.text) == 0
            && known.known_names(&flat(&copy.text)) == 0
            && {
                let found = places(text, &copy.text, MAX_PLACES + 1);
                !found.is_empty()
                    && found.len() <= MAX_PLACES
                    && found.len() >= places(&copy.document, &copy.text, found.len() + 1).len()
                    && found.into_iter().all(|range| {
                        matches!(
                            self.selection_check(text, range),
                            Some(SelectionCheck::Clean)
                        )
                    })
            };
        if clean {
            ClipboardItem::new_string(copy.text.clone())
        } else {
            crate::review::restored_clipboard::item(copy.text.clone())
        }
    }

    /// Replacing is allowed now, as for Replace all.
    fn can_replace(&self) -> bool {
        !self.pii.scanning() && self.can_copy_markdown()
    }

    /// The clipboard item for Copy Markdown of `range` of the editor's
    /// text: the Markdown as written, aliases and all, checked as such.
    pub(crate) fn hand_copy_item(&self, range: Range<usize>, cx: &App) -> ClipboardItem {
        let editor = self.editor.read(cx);
        let text = editor.text();
        let copy = text[range.clone()].to_owned();
        match self
            .hand_copy_check(CopyFrom::Markdown, text, range, cx)
            .metadata
        {
            Some(metadata) => ClipboardItem::new_string_with_metadata(copy, metadata),
            None => ClipboardItem::new_string(copy),
        }
    }

    /// The menu's "Replace N and Copy" (`label`) on `range` of the text
    /// `from` shows (`editor`): replaced and copied only while the check
    /// still offers that label, so a menu left open while proposals
    /// changed replaces nothing it did not name.
    pub(crate) fn copy_action(
        &mut self,
        from: CopyFrom,
        editor: &gpui::Entity<mdoc_editor::EditorState>,
        range: Range<usize>,
        label: &str,
        cx: &mut Context<Self>,
    ) {
        let text = editor.read(cx).text().to_owned();
        let offered = self.hand_copy_check(from, &text, range.clone(), cx).action;
        if offered.as_deref() == Some(label) {
            self.replace_and_copy(range, cx);
        }
    }

    /// "Replace N and Copy" on `range` of the editor's text: its proposals
    /// replaced as Replace all replaces them (`Review::selection_plans`),
    /// with the aliases there whose identity was renamed since, as one
    /// undo step, then that selection, widened over a proposal across its
    /// edge, copied and marked unless now clean. Silent, as ⌘C is.
    fn replace_and_copy(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if !self.can_replace() || !self.follow_stored_in_place(cx) {
            return;
        }
        let editor = self.editor.read(cx);
        let (source, revision, before) = (
            editor.text().to_owned(),
            editor.revision(),
            editor.history_id(),
        );
        let planned = match (self.pii.review).selection_plans(&source, range.clone()) {
            Ok(planned) => planned,
            Err(error) => {
                let left = self.pii.review.selected_run_on(&source, &range);
                let why = left.map(|left| text::change_in_text(left, InTextCause::RunsOn));
                self.pii.error = why.or(Some(error));
                cx.notify();
                return;
            }
        };
        if !planned.plans.is_empty() {
            let review = &self.pii.review;
            // A proposal's own wording; a corrected alias's original.
            let originals: Vec<_> = (planned.plans.iter())
                .map(|plan| {
                    (review.applied().iter())
                        .find(|applied| applied.range == plan.range)
                        .map_or_else(
                            || plan.before.clone(),
                            |applied| review.applied_wording(applied),
                        )
                })
                .collect();
            let count = originals.len();
            let Some(after) = self.commit_plans(revision, &planned.plans, None, cx) else {
                return;
            };
            self.record_decision(before, Decision::Apply(Mentions::of(originals)), cx);
            self.pii.mapping.record_applied(count, after);
            self.flash_notice(cx);
            self.pii.reviewing = true;
            self.pii.review.refresh(self.editor.read(cx).text());
            self.review_changed(cx);
        }
        self.editor
            .update(cx, |editor, cx| editor.set_selection(planned.after, cx));
        // The point of the item: a copy safe to share, so the aliases as
        // written, never the wording Text draws over them.
        let range = self.editor.read(cx).copy_selection_range();
        let text = self.editor.read(cx).text();
        let copy = text[range.clone()].to_owned();
        let item = match self.selection_check(text, range) {
            Some(SelectionCheck::Clean) => ClipboardItem::new_string(copy.clone()),
            _ => match marked().metadata {
                Some(metadata) => ClipboardItem::new_string_with_metadata(copy.clone(), metadata),
                None => ClipboardItem::new_string(copy.clone()),
            },
        };
        crate::app::clipboard::write(cx, item);
        // Its aliases left: the window records them.
        cx.emit(crate::workspace::TabEvent::Left(copy));
        cx.notify();
    }
}

/// `text` with every run of whitespace read as one space, none at its ends.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// `known` with each wording also read as [`flat`] reads it: a name split
/// over lines is still that name.
fn flat_wordings_too(mut known: Restorable) -> Restorable {
    for name in &mut known.names {
        let flats: Vec<_> = (name.wordings.iter())
            .filter(|(_, wording)| flat(wording) != **wording)
            .map(|(id, wording)| (id.clone(), flat(wording).into()))
            .collect();
        name.wordings.extend(flats);
    }
    let flats: Vec<_> = (known.pending.iter())
        .filter(|pending| flat(&pending.wording) != *pending.wording)
        .map(|pending| mdoc_pii::restore::Pending {
            wording: flat(&pending.wording).into(),
            ..pending.clone()
        })
        .collect();
    known.pending.extend(flats);
    known
}

/// Where `needle` stands in `text` as whole words, with every run of
/// whitespace in either read as one space: the byte ranges in `text`,
/// overlapping ones included ("New York, New York" twice in "New York, New
/// York, New York"), the first `most` of them.
pub(super) fn places(text: &str, needle: &str, most: usize) -> Vec<Range<usize>> {
    let needle = flat(needle);
    if needle.is_empty() {
        return Vec::new();
    }
    // `text` with its whitespace collapsed, and where each byte came from.
    let mut collapsed = String::with_capacity(text.len());
    let mut from = Vec::with_capacity(text.len());
    let mut space = false;
    for (at, c) in text.char_indices() {
        if c.is_whitespace() {
            space = !collapsed.is_empty();
            continue;
        }
        if std::mem::take(&mut space) {
            collapsed.push(' ');
            from.push(at);
        }
        let before = collapsed.len();
        collapsed.push(c);
        from.extend(std::iter::repeat_n(at, collapsed.len() - before));
    }
    // Whole words only: "Ann" is not in "Annual". A note marker after a
    // word ends it ("Ann¹"), as the review reads words.
    let word = |c: Option<char>| c.is_some_and(char::is_alphanumeric);
    let word_after =
        |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() && !mdoc_pii::view::note_marker(c));
    let mut found = Vec::new();
    let mut at = 0;
    while found.len() < most
        && let Some(start) = collapsed[at..].find(&needle).map(|i| at + i)
    {
        let (before, after) = (&collapsed[..start], &collapsed[start + needle.len()..]);
        if !(word(before.chars().next_back()) && word(needle.chars().next()))
            && !(word_after(after.chars().next()) && word(needle.chars().next_back()))
        {
            let last = start + needle.len() - 1;
            let end = from[last] + text[from[last]..].chars().next().map_or(0, char::len_utf8);
            found.push(from[start]..end);
        }
        // The next may overlap this one.
        at = start + collapsed[start..].chars().next().map_or(1, char::len_utf8);
    }
    found
}
