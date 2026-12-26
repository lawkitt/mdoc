//! A selection the user copies by hand: the user's own copy, never
//! blocked, but recorded as it leaves (`DocumentView::left_by_hand`). A copy
//! of the document's text, in Edit, Original, Pseudonymized or Side by
//! side, is marked as a restored reply's copy is (`crate::review::restored_clipboard`)
//! unless the core finds it clean (`OpenDocument::check_selection`):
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
use super::{shown::Kind, text};
use crate::document::DocumentView;
use crate::review::decision_log::{Decision, Mentions};
use gpui::{App, ClipboardItem, Context, WeakEntity};
use mdoc_editor::CopyCheck;
use mdoc_session::open::{SelectionCheck, Spot};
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
                let now = (editor.revision(), self.pii.shown.revision);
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
            Some(SelectionCheck::NotClean { proposals, .. })
                if proposals > 0 && self.can_replace() =>
            {
                CopyCheck {
                    action: Some(text::replace_and_copy_selection(proposals as usize).into()),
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
        // The editor may be a key ahead.
        (self.pii.open.text() == text).then(|| self.pii.open.check_selection(range))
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
        let clean = !copy.uncertain
            && self.review_settled()
            && !self.pii.open.needs_scan()
            && self.pii.open.masked(&copy.text).as_ref() == Some(&copy.text)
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
    /// replaced as Replace all replaces them, as one undo step, then that
    /// selection, widened over a proposal across its edge, copied and marked
    /// unless now clean. Silent, as ⌘C is.
    fn replace_and_copy(&mut self, range: Range<usize>, cx: &mut Context<Self>) {
        if !self.can_replace() {
            return;
        }
        let range = self.pii.open.with_whole_proposals(range);
        let words: Vec<_> = (self.pii.shown.all(Kind::Asked))
            .filter(|place| place.range.start < range.end && range.start < place.range.end)
            .map(|place| (place.at, place.label()))
            .collect();
        // The real words stay where they are.
        let real = self.pii.open.real(&range);
        let did = self.act(cx, |open, vault| open.replace_all(vault, Some(range)));
        // Refused, nothing is copied: the clipboard keeps what it had.
        let Some(did) = did else {
            return;
        };
        if did.answer > 0 {
            let replaced = |at: &Spot| {
                (self.pii.shown.at(*at)).is_some_and(|place| place.kind == Kind::Replaced)
            };
            let words = words.into_iter().filter(|(at, _)| replaced(at));
            let words: Vec<_> = words.map(|(_, words)| words).collect();
            let count = words.len();
            self.record_decision(did.before, Decision::Apply(Mentions::of(words)), cx);
            let after = self.editor.read(cx).history_id();
            self.pii.mapping.record_applied(count, after);
            self.flash_notice(cx);
            self.pii.reviewing = true;
            self.sync_annotations(cx);
        }
        let selected = self.pii.open.shown(&real);
        self.editor
            .update(cx, |editor, cx| editor.set_selection(selected, cx));
        // The point of the item: a copy safe to share, so the aliases as
        // written, never the wording Text draws over them.
        let range = self.editor.read(cx).copy_selection_range();
        let copy = self.editor.read(cx).text()[range.clone()].to_owned();
        let item = match self.selection_check(self.editor.read(cx).text(), range.clone()) {
            Some(SelectionCheck::Clean) => ClipboardItem::new_string(copy.clone()),
            _ => crate::review::restored_clipboard::item(copy.clone()),
        };
        crate::app::clipboard::write(cx, item);
        self.left_by_hand(range, &copy, cx);
        cx.notify();
    }
}

/// `text` with every run of whitespace read as one space, none at its ends.
fn flat(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
