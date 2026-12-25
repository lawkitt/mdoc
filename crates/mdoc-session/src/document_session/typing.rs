//! Edit mode: typed edits from the phone's text view, as "Typing" steps in the
//! one undo line. A run of one-character inserts, each where the last ended,
//! or a run of deletes is one step, as desktop's editor coalesces typing. Each
//! edit returns a small [`Typed`], never the whole snapshot: the view already
//! shows the text.
use super::{CoreError, Document, DocumentSession, StepKind, no_document, snapshot, span};
use crate::{
    document_session::ReviewSnapshot,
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
    /// alias that was typed into goes whole.
    pub edits: Vec<EditorEdit>,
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
    /// text.
    pub fn type_text(&self, range: TextRange, text: String) -> Result<Typed, CoreError> {
        let range = span(range);
        let run = Run::of(&range, &text);
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let goes_on = document.line.run.joins(run, range.start) && document.is_typing();
        document.edit(&[(range, text)], StepKind::Typing, run, goes_on)
    }

    /// Apply one edit-mode command's edits (a toolbar or formatting-keyboard
    /// button, ⌘B, the link sheet: `editor_*`'s answer as the view applied it)
    /// as a "Formatting" step of its own, which typing never joins. The edits
    /// are sorted and in UTF-8 offsets of the text before any of them.
    pub fn format_text(&self, edits: Vec<EditorEdit>) -> Result<Typed, CoreError> {
        let edits: Vec<_> = (edits.into_iter())
            .map(|edit| (span(edit.range), edit.text))
            .collect();
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        document.edit(&edits, StepKind::Formatting, Run::None, false)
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

impl Document {
    fn edit(
        &mut self,
        edits: &[(Range<usize>, String)],
        kind: StepKind,
        run: Run,
        goes_on: bool,
    ) -> Result<Typed, CoreError> {
        let before = self.open.text();
        let mut end = 0;
        for (range, _) in edits {
            if range.start < end || before.get(range.clone()).is_none() {
                return Err(CoreError::invalid("The edit is not in the text."));
            }
            end = range.end;
        }
        let changes = |(range, new): &&(Range<usize>, String)| before[range.clone()] != **new;
        let edits: Vec<_> = edits.iter().filter(changes).collect();
        let places = self.open.state().places.len();
        let mut left = Vec::new();
        if !edits.is_empty() {
            let mut text = before.to_owned();
            for (range, new) in edits.iter().rev() {
                text.replace_range(range.clone(), new);
            }
            let edits = edits.iter().map(|(range, new)| SourceEdit {
                range: range.clone(),
                new_len: new.len(),
            });
            left = self.typed(edits.collect(), &text, kind, goes_on)?;
            // The caret isn't where the run ended once an alias went.
            self.line.run = if left.is_empty() { run } else { Run::None };
        }
        let text = self.open.text();
        Ok(Typed {
            text_revision: snapshot::text_revision(text),
            utf16_len: text.encode_utf16().count() as u64,
            new_step: !edits.is_empty() && !goes_on,
            broke_alias: self.open.state().places.len() < places,
            can_undo: self.line.undo_step().is_some(),
            can_redo: self.line.redo_step().is_some(),
            edits: (left.into_iter())
                .map(|edit| EditorEdit {
                    range: TextRange::of(&edit.range),
                    text: edit.new,
                })
                .collect(),
        })
    }
}
