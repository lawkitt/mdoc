//! Compare's read-only views: Side by side and the Reply. Side by side sets the original wording beside
//! the pseudonymized text, both formatted like the editor, scrolling
//! together. Live: it follows every change to the applied replacements, with
//! the editor's replacement motion.
mod actions;
mod view;
use super::text;
use super::{APPLIED_ID, CopyFrom};
// What the moved bodies reach as `super::` from `actions`.
use super::{check_hand_copies, restore};
use crate::ui::style;
use gpui::{Entity, FocusHandle, Pixels, Subscription};
use std::{collections::HashMap, ops::Range};

/// A column's heading, as tall as the Original's bar.
const HEADING_HEIGHT: f32 = 38.;

/// Which columns an open before/after view shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CompareMode {
    /// Both columns; without room for them, the text shows instead.
    Side,
    /// The restored AI reply, read-only.
    Reply,
}

/// The two read-only editors of an open before/after view.
pub(crate) struct CompareState {
    original: Entity<mdoc_editor::EditorState>,
    current: Entity<mdoc_editor::EditorState>,
    /// The Reply view's editor.
    reply: Entity<mdoc_editor::EditorState>,
    pub(super) left: gpui::ScrollHandle,
    pub(super) right: gpui::ScrollHandle,
    reply_scroll: gpui::ScrollHandle,
    /// The reply's restoration and the theme the Reply view shows.
    reply_key: Option<(u64, style::Theme)>,
    /// Scroll offsets at the last render, to tell which pane moved.
    last: std::cell::Cell<(Pixels, Pixels)>,
    /// Which of Text and For AI the other follows, once one has moved.
    text_leads: std::cell::Cell<Option<bool>>,
    /// The note above For AI's text, as last drawn.
    note_height: std::rc::Rc<std::cell::Cell<Pixels>>,
    focus: FocusHandle,
    /// Editor/review revisions and theme shown; warm renders do no content scan.
    key: Option<(u64, u64, style::Theme)>,
    /// Per shown annotation id: its alias and its span in the original text.
    shown: HashMap<u64, (String, Range<usize>)>,
    /// The original text shown, and each mark's (original, pseudonymized) span.
    before: String,
    marks: Vec<(Range<usize>, Range<usize>)>,
    /// Opening hid the PDF preview; closing shows it again.
    hid_preview: bool,
    /// Side by side waits for room: the text shows in its place.
    waiting: std::cell::Cell<bool>,
    pub(crate) mode: CompareMode,
    _subscriptions: [Subscription; 3],
}

/// A kept replacement: its input index and its span in the original and in
/// the pseudonymized text.
type Mark = (usize, Range<usize>, Range<usize>);

/// The whole original text and its marks.
pub(crate) fn compare_texts(after: &str, applied: &[(Range<usize>, &str)]) -> (String, Vec<Mark>) {
    let mut before = String::with_capacity(after.len());
    let mut marks = Vec::new();
    let mut at = 0;
    for (i, (range, original)) in applied.iter().enumerate() {
        if range.start < at || range.end > after.len() {
            continue;
        }
        before.push_str(&after[at..range.start]);
        let mark = before.len();
        before.push_str(original);
        marks.push((i, mark..before.len(), range.clone()));
        at = range.end;
    }
    before.push_str(&after[at..]);
    (before, marks)
}

/// Map an offset in the original text to the pseudonymized text, given each
/// mark's (original, pseudonymized) span; inside a mark it lands on its start.
fn to_after(offset: usize, marks: &[(Range<usize>, Range<usize>)]) -> usize {
    mapped_offset(offset, marks, false)
}

fn to_before(offset: usize, marks: &[(Range<usize>, Range<usize>)]) -> usize {
    mapped_offset(offset, marks, true)
}

fn mapped_offset(offset: usize, marks: &[(Range<usize>, Range<usize>)], reverse: bool) -> usize {
    let pair = |(before, after): &(Range<usize>, Range<usize>)| {
        if reverse {
            (after.clone(), before.clone())
        } else {
            (before.clone(), after.clone())
        }
    };
    let next = marks.partition_point(|mark| pair(mark).0.end <= offset);
    if let Some(mark) = marks.get(next) {
        let (from, to) = pair(mark);
        if from.start < offset {
            return to.start;
        }
    }
    let shift = next.checked_sub(1).map_or(0, |previous| {
        let (from, to) = pair(&marks[previous]);
        to.end as isize - from.end as isize
    });
    offset.saturating_add_signed(shift)
}

impl CompareState {
    /// The For AI column, whose text is the document's own.
    pub(crate) fn for_ai_column(&self) -> (&Entity<mdoc_editor::EditorState>, &gpui::ScrollHandle) {
        (&self.current, &self.right)
    }
    pub(crate) fn reply_editor(&self) -> &Entity<mdoc_editor::EditorState> {
        &self.reply
    }
    /// `range` of the Original column's `text` as a range of the editor's
    /// text, when the column shows that text and review (`now`: their
    /// revisions) and no restored name lies in or across `range`; outside
    /// the restored names the two texts are the same.
    pub(super) fn original_in_editor(
        &self,
        text: &str,
        range: Range<usize>,
        now: (u64, u64),
    ) -> Option<Range<usize>> {
        let shown = self
            .key
            .is_some_and(|(editor, review, _)| (editor, review) == now);
        let restored = (self.marks.iter())
            .any(|(before, _)| before.start < range.end && range.start < before.end);
        (shown && self.before == text && !restored)
            .then(|| to_after(range.start, &self.marks)..to_after(range.end, &self.marks))
    }
}

#[cfg(test)]
impl CompareState {
    /// The original text shown.
    #[cfg(test)]
    pub(crate) fn original_text(&self) -> &str {
        &self.before
    }
    /// The Reply view's text.
    pub(crate) fn reply_text(&self, cx: &gpui::App) -> String {
        self.reply.read(cx).text().to_owned()
    }
    /// The Original and Pseudonymized columns' editors.
    pub(crate) fn columns(
        &self,
    ) -> (
        Entity<mdoc_editor::EditorState>,
        Entity<mdoc_editor::EditorState>,
    ) {
        (self.original.clone(), self.current.clone())
    }
}
