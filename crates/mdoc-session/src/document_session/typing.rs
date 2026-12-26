//! Edit mode: typed edits from the phone's text view, as "Typing" steps in the
//! one undo line. A run of one-character inserts, each where the last ended,
//! or a run of deletes is one step, as desktop's editor coalesces typing. Each
//! edit returns a small [`Typed`], never the whole snapshot: the view already
//! shows the text.
use super::{CoreError, Document, DocumentSession, StepKind, no_document, snapshot, span};
use crate::{
    document_session::ReviewSnapshot,
    open::Edit,
    text::{EditorEdit, TextRange},
};
use mdoc_history::SourceEdit;
use std::ops::Range;

/// The typing run the next edit may join.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Run {
    /// None: the next edit starts a step.
    #[default]
    None,
    /// One-character inserts whose caret ended at this byte.
    Insert(usize),
    /// Deletes.
    Delete,
}

impl Run {
    /// The run an edit of `range` to `text` makes.
    fn of(range: &Range<usize>, text: &str) -> Self {
        // Desktop counts grapheme clusters; an emoji of several characters
        // only becomes a step of its own here.
        let one_character = text.chars().count() == 1;
        if text.is_empty() {
            Self::Delete
        } else if range.is_empty() && text != "\n" && one_character {
            Self::Insert(range.start + text.len())
        } else {
            Self::None
        }
    }

    /// Whether `next`, an edit at `start`, joins this run.
    fn joins(self, next: Self, start: usize) -> bool {
        match (self, next) {
            (Self::Insert(end), Self::Insert(_)) => end == start,
            (Self::Delete, Self::Delete) => true,
            _ => false,
        }
    }
}

/// What one typed edit did, for the edit view: small, since it comes back on
/// every keystroke (the full snapshot follows the typing pause).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    /// The edits left to make in the view, in order, outside its own Undo: an
    /// alias that was typed into goes whole, and one that others changed is
    /// another.
    pub edits: Vec<EditorEdit>,
    /// The revision of the view's text before it makes them: what is typed in
    /// that is still placed.
    pub view_revision: u64,
    /// The text's revision after them (`ReviewSnapshot::text_revision`).
    pub text_revision: u64,
    /// Its length in UTF-16 code units after them: the view compares it with
    /// its own, and takes the whole text again if they differ.
    pub utf16_len: u64,
    /// The edit started a new undo step rather than joining the last one.
    pub new_step: bool,
    /// An alias went with it: what stood there is a name no more.
    pub broke_alias: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

impl DocumentSession {
    /// Replace `range` (UTF-8 offsets into the text) with `text`, as typed in
    /// edit mode. The platform sends committed text only, never marked (IME)
    /// text. `revision`: that of the text it was typed in, as the view may not
    /// have heard yet of what others changed.
    pub fn type_text(
        &self,
        range: TextRange,
        text: String,
        revision: u64,
    ) -> Result<Typed, CoreError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let mut edits = [(span(range), text)];
        let late = document.place(&mut edits, revision)?;
        let [(range, text)] = &edits;
        let run = Run::of(range, text);
        let joins = late.is_none() && document.line.run.joins(run, range.start);
        let goes_on = joins && document.is_typing();
        document.edit(&edits, late, StepKind::Typing, run, goes_on)
    }

    /// Apply one edit-mode command's edits (a toolbar or formatting-keyboard
    /// button, ⌘B, the link sheet: `editor_*`'s answer as the view applied it)
    /// as a "Formatting" step of its own, which typing never joins. The edits
    /// are sorted and in UTF-8 offsets of the text before any of them, which
    /// has `revision`.
    pub fn format_text(&self, edits: Vec<EditorEdit>, revision: u64) -> Result<Typed, CoreError> {
        let mut edits: Vec<_> = (edits.into_iter())
            .map(|edit| (span(edit.range), edit.text))
            .collect();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let late = document.place(&mut edits, revision)?;
        document.edit(&edits, late, StepKind::Formatting, Run::None, false)
    }

    /// The next typed edit starts an undo step of its own: the caret moved
    /// away, or edit mode ended.
    pub fn end_typing(&self) {
        if let Some(document) = self.lock_document().as_mut() {
            document.line.run = Run::None;
        }
    }

    /// After a typing pause: what the document asks about now, looked up
    /// without holding it. A typed edit meanwhile leaves it for the next pause.
    pub fn discover(&self) -> Result<ReviewSnapshot, CoreError> {
        let look = {
            let guard = self.lock_document();
            guard.as_ref().ok_or_else(no_document)?.open.look()
        };
        let asked = look.ask();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        document.open.take(asked);
        Ok(document.snapshot())
    }
}

/// The text that the view shows, where that is older than the document's.
pub(super) struct Shown {
    text: String,
    revision: u64,
    /// What the view has yet to make, in `text`.
    missed: Vec<Edit>,
    /// The revision that it comes to with them: no other text is placed by it.
    now: u64,
}

impl Shown {
    pub(super) fn new(text: String, missed: Vec<Edit>, now: &str) -> Self {
        Self {
            revision: snapshot::text_revision(&text),
            text,
            missed,
            now: snapshot::text_revision(now),
        }
    }
}

/// `text` with the sorted `edits` made; refused where one is not in it.
fn with(text: &str, edits: &[(Range<usize>, String)]) -> Result<String, CoreError> {
    let (mut made, mut last) = (String::with_capacity(text.len()), 0);
    let outside = || CoreError::invalid("The edit is not in the text.");
    for (range, new) in edits {
        text.get(range.clone()).ok_or_else(outside)?;
        made += text.get(last..range.start).ok_or_else(outside)?;
        made += new;
        last = range.end;
    }
    Ok(made + &text[last..])
}

fn source(range: &Range<usize>, new: &str) -> SourceEdit {
    SourceEdit {
        range: range.clone(),
        new_len: new.len(),
    }
}

/// Where `range` is once the sorted `edits` were made; none where one of them
/// is in it.
fn after(range: &Range<usize>, edits: &[SourceEdit]) -> Option<Range<usize>> {
    let mut moved = 0;
    for edit in edits {
        if edit.range.end <= range.start {
            moved += edit.new_len as isize - edit.range.len() as isize;
        } else if edit.range.start < range.end {
            return None;
        }
    }
    let at = |at: usize| at.saturating_add_signed(moved);
    Some(at(range.start)..at(range.end))
}

impl Document {
    /// Puts `edits`, made in the text of `revision`, where they belong in the
    /// text as it is now. What the view shows with them, where it has yet to
    /// make what others changed. Refused where they are in such a change, or
    /// in a text that the view can't have.
    fn place(
        &self,
        edits: &mut [(Range<usize>, String)],
        revision: u64,
    ) -> Result<Option<Shown>, CoreError> {
        let now = snapshot::text_revision(self.open.text());
        if revision == now {
            return Ok(None);
        }
        let elsewhere = || CoreError::invalid("The edit is of another text.");
        let known = |one: &&Shown| (one.revision, one.now) == (revision, now);
        let shown = self.shown.as_ref().filter(known);
        let shown = shown.ok_or_else(elsewhere)?;
        let text = with(&shown.text, edits)?;
        let mut missed = shown.missed.clone();
        let changed: Vec<_> = (missed.iter().map(|one| source(&one.range, &one.new))).collect();
        let made: Vec<_> = (edits.iter().map(|(range, new)| source(range, new))).collect();
        for (range, _) in edits {
            *range = after(range, &changed).ok_or_else(elsewhere)?;
        }
        for one in &mut missed {
            one.range = after(&one.range, &made).ok_or_else(elsewhere)?;
        }
        Ok(Some(Shown::new(text, missed, self.open.text())))
    }

    /// `late`: what [`Self::place`] says the view shows.
    fn edit(
        &mut self,
        edits: &[(Range<usize>, String)],
        late: Option<Shown>,
        kind: StepKind,
        run: Run,
        goes_on: bool,
    ) -> Result<Typed, CoreError> {
        let before = self.open.text();
        let text = with(before, edits)?;
        let changes = |(range, new): &&(Range<usize>, String)| before[range.clone()] != **new;
        let edits: Vec<_> = (edits.iter().filter(changes))
            .map(|(range, new)| source(range, new))
            .collect();
        let places = self.open.state().places.len();
        let (mut left, new_step) = (Vec::new(), !edits.is_empty() && !goes_on);
        if !edits.is_empty() {
            left = self.typed(edits, &text, kind, goes_on)?;
            // The caret isn't where the run ended once an alias went.
            self.line.run = if left.is_empty() { run } else { Run::None };
        }
        let mut shown = late.unwrap_or_else(|| Shown::new(text, Vec::new(), self.open.text()));
        let missed: Vec<_> = (shown.missed.iter())
            .map(|one| source(&one.range, &one.new))
            .collect();
        let back = mdoc_history::inverse_edits(&missed);
        shown.missed.extend(left.into_iter().filter_map(|edit| {
            let range = after(&edit.range, &back)?;
            Some(Edit { range, ..edit })
        }));
        (shown.missed).sort_by_key(|edit| edit.range.start);
        let text = self.open.text();
        let typed = Typed {
            view_revision: shown.revision,
            text_revision: snapshot::text_revision(text),
            utf16_len: text.encode_utf16().count() as u64,
            new_step,
            broke_alias: self.open.state().places.len() < places,
            can_undo: self.line.undo_step().is_some(),
            can_redo: self.line.redo_step().is_some(),
            edits: (shown.missed.iter())
                .map(|edit| EditorEdit {
                    range: TextRange::of(&edit.range),
                    text: edit.new.clone(),
                })
                .collect(),
        };
        shown.now = typed.text_revision;
        self.shown = (!shown.missed.is_empty()).then_some(shown);
        Ok(typed)
    }
}
