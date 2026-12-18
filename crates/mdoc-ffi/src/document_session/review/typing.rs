//! Typing in edit mode: the phone applies plain typing in its
//! text view and sends each committed edit here, where it joins the undo
//! line as a "Typing" step beside review decisions. A run of one-character
//! inserts, each where the last ended, or a run of deletes is one step, as
//! desktop's editor coalesces typing (`crates/mdoc-editor/src/input.rs`
//! `record_edit`); the states inside a run are not retained, so the review
//! composes the run's edits into one (`mdoc_pii::tracking`). Proposals and
//! applied aliases follow the edits through `Review::on_transaction`;
//! discovery waits for the typing pause (`DocumentSession::discover`).
//!
//! The editor core takes the coalescing rule over
//! once it is exported; until then it lives here, its one place.
use super::{Focus, ReviewText, Step, StepKind};
use crate::CoreError;
use mdoc_history::Copied;
use mdoc_pii::{Detection, DiscoveryInput, DiscoveryResult, EditedText};
use std::ops::Range;

/// The typing run the next edit may join, as desktop's `EditKind`.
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

/// What one typed edit did, for the edit view: small, since it comes back
/// on every keystroke (the full snapshot follows the typing pause).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Typed {
    /// The text's revision after the edit (`ReviewSnapshot::text_revision`).
    pub text_revision: u64,
    /// The text's length in UTF-16 code units: the view compares it with
    /// its own, and sends its whole text again if they differ.
    pub utf16_len: u64,
    /// The edit started a new undo step rather than joining the last one.
    pub new_step: bool,
    /// The edit overlapped an applied alias, which stops tracking it: that
    /// mention won't restore.
    pub broke_alias: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

/// One of a command's edits, in the offsets of the text before any of them.
pub struct FormatEdit {
    pub range: Range<usize>,
    pub text: String,
    /// Where the end of `text` is copied from, if it is.
    pub copied: Option<Range<usize>>,
}

impl Run {
    /// The run an edit of `range` to `text` makes.
    fn of(range: &Range<usize>, text: &str) -> Self {
        if text.is_empty() {
            Self::Delete
        } else if range.is_empty() && text != "\n" && one_character(text) {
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

/// One character as typed. Desktop counts grapheme clusters; a scalar is
/// close enough for a phone keyboard, where a multi-scalar emoji only
/// becomes a step of its own.
fn one_character(text: &str) -> bool {
    let mut chars = text.chars();
    chars.next().is_some() && chars.next().is_none()
}

impl ReviewText {
    /// Replace `range` with `text`, as typed in edit mode: one "Typing"
    /// step, or part of the last one when it continues its run. An edit
    /// that changes nothing makes no step. Refuses ranges outside the text
    /// or inside a character.
    pub fn type_edit(&mut self, range: Range<usize>, text: &str) -> Result<Typed, CoreError> {
        if range.start > range.end
            || range.end > self.text.len()
            || !self.text.is_char_boundary(range.start)
            || !self.text.is_char_boundary(range.end)
        {
            return Err(CoreError::invalid("The edit is not in the text."));
        }
        let run = Run::of(&range, text);
        let applied = self.review.applied().len();
        let mut new_step = false;
        if self.text.get(range.clone()) != Some(text) {
            let edits = [(range.clone(), text.to_owned())];
            if self.continues_typing(run, range.start) {
                self.sync_ids();
                self.commit_checked(&edits);
                self.edits.clear();
            } else {
                new_step = true;
                let step = Step::new(StepKind::Typing, String::new(), Focus::default());
                self.step(step, |document, _| {
                    document.commit_checked(&edits);
                    Ok(())
                })?;
            }
            self.typing = run;
        }
        Ok(Typed {
            text_revision: self.text_revision,
            utf16_len: self.text.encode_utf16().count() as u64,
            new_step,
            broke_alias: self.review.applied().len() < applied,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
        })
    }

    /// One edit-mode command's edits (sorted, not overlapping, in the
    /// offsets of the text before any of them): a "Formatting" step of its
    /// own, which typing never joins. Edits that change nothing make no
    /// step. Refuses edits outside the text, inside a character or out of
    /// order, and a copy of other text.
    pub fn format_edit(&mut self, edits: Vec<FormatEdit>) -> Result<Typed, CoreError> {
        let mut end = 0;
        for edit in &edits {
            let FormatEdit {
                range,
                text,
                copied,
            } = edit;
            if range.start < end
                || range.start > range.end
                || range.end > self.text.len()
                || !self.text.is_char_boundary(range.start)
                || !self.text.is_char_boundary(range.end)
                || copied.as_ref().is_some_and(|from| {
                    !(self.text.get(from.clone())).is_some_and(|copy| text.ends_with(copy))
                })
            {
                return Err(CoreError::invalid("The edit is not in the text."));
            }
            end = range.end;
        }
        let applied = self.review.applied().len();
        let (mut made, mut copies, mut delta) = (Vec::new(), Vec::new(), 0isize);
        for edit in edits {
            if self.text.get(edit.range.clone()) == Some(edit.text.as_str()) {
                continue;
            }
            let end = edit.range.start.saturating_add_signed(delta) + edit.text.len();
            copies.extend(edit.copied.map(|from| Copied {
                to: end - from.len(),
                from,
            }));
            delta += edit.text.len() as isize - edit.range.len() as isize;
            made.push((edit.range, edit.text));
        }
        let edits = made;
        let new_step = !edits.is_empty();
        if new_step {
            let step = Step::new(StepKind::Formatting, String::new(), Focus::default());
            self.step(step, |document, _| {
                document.commit_copying(&edits, copies);
                Ok(())
            })?;
        }
        self.typing = Run::None;
        Ok(Typed {
            text_revision: self.text_revision,
            utf16_len: self.text.encode_utf16().count() as u64,
            new_step,
            broke_alias: self.review.applied().len() < applied,
            can_undo: self.can_undo(),
            can_redo: self.can_redo(),
        })
    }

    /// The next typed edit starts a step of its own: the caret moved, or
    /// the view committed something other than a keystroke.
    pub fn end_typing(&mut self) {
        self.typing = Run::None;
    }

    /// The edit joins the current step: the last step is typing, its run
    /// goes on here, and nothing was undone since.
    fn continues_typing(&self, run: Run, start: usize) -> bool {
        self.typing.joins(run, start)
            && self.can_undo()
            && self.redo.is_empty()
            && self
                .step
                .as_ref()
                .is_some_and(|s| s.kind == StepKind::Typing)
    }

    /// Discovery after a typing pause (desktop's `schedule_pii_discovery`):
    /// more mentions of the names under review, in what was typed. Returns
    /// whether the review changed.
    #[cfg(test)]
    pub fn discover(&mut self) -> bool {
        let Some(input) = self.discovery_input() else {
            return false;
        };
        input
            .run(&std::sync::atomic::AtomicBool::new(false))
            .is_some_and(|result| self.apply_discovery(result))
    }

    /// What discovery reads, while edits wait for it; it runs without the
    /// session's lock, so typing goes on meanwhile.
    pub fn discovery_input(&self) -> Option<DiscoveryInput> {
        self.review
            .awaiting_discovery()
            .then(|| self.review.discovery_input())
    }

    /// Discovery's result, unless the text changed since its input: then
    /// the next pause runs it again. Returns whether the review changed.
    pub fn apply_discovery(&mut self, result: DiscoveryResult) -> bool {
        self.review.apply_discovery(result)
    }

    /// The paragraphs edits changed since they were scanned, to scan at
    /// Done (`DocumentSession::scan_edits`); `None` when none did.
    pub fn edited_text(&self) -> Option<EditedText> {
        self.review.edited_text()
    }

    /// A scan of `edited`'s text, taken as a fresh scan's finds. False,
    /// with nothing taken, when the text changed since `edited` was read.
    pub fn ingest_edited(
        &mut self,
        edited: &EditedText,
        detections: Vec<Detection>,
    ) -> Result<bool, CoreError> {
        let text = self.text.clone();
        (self.review)
            .ingest_edited(&text, edited, detections)
            .map_err(CoreError::review)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdoc_pii::{Category, Detection, Recognizer};

    fn document(text: &str, names: &[&str]) -> ReviewText {
        let mut document = ReviewText::new(text.to_owned());
        let detections = names
            .iter()
            .flat_map(|name| {
                text.match_indices(name).map(|(start, _)| Detection {
                    range: start..start + name.len(),
                    category: Category::Person,
                    score: 1.0,
                    recognizer: Recognizer::Model,
                })
            })
            .collect();
        document.ingest(detections).unwrap();
        document
    }

    /// Types `text` one character at a time from byte `at`.
    fn type_at(document: &mut ReviewText, mut at: usize, text: &str) -> Vec<Typed> {
        text.chars()
            .map(|c| {
                let typed = document.type_edit(at..at, &c.to_string()).unwrap();
                at += c.len_utf8();
                typed
            })
            .collect()
    }

    fn proposed(document: &ReviewText) -> Vec<String> {
        document
            .review
            .candidates()
            .iter()
            .map(|c| document.text[c.range.clone()].to_owned())
            .collect()
    }

    #[test]
    fn undo_runs_across_typing_and_decisions() {
        let mut document = document("Ann Lee signed.", &["Ann Lee"]);
        let range = document.review.candidates()[0].range.clone();
        document.replace(range, super::super::Scope::This).unwrap();
        assert_eq!(document.text, "PERSON_1 signed.");
        let end = document.text.len() - 1;
        type_at(&mut document, end, " today");
        assert_eq!(document.text, "PERSON_1 signed today.");
        // Typing, then the decision, then forward again.
        assert!(document.undo());
        assert_eq!(document.redo_step().unwrap().0.kind, StepKind::Typing);
        assert_eq!(document.text, "PERSON_1 signed.");
        assert!(document.undo());
        assert_eq!(document.redo_step().unwrap().0.kind, StepKind::Replace);
        assert_eq!(document.text, "Ann Lee signed.");
        assert!(document.redo() && document.redo());
        assert_eq!(document.text, "PERSON_1 signed today.");
        assert_eq!(document.review.applied().len(), 1);
        // A decision after typing ends the run: typing on is a new step.
        let undo = document.undo.len();
        let end = document.text.len() - 1;
        assert!(type_at(&mut document, end, "!")[0].new_step);
        assert_eq!(document.undo.len(), undo + 1);
    }

    #[test]
    fn proposals_follow_typing_and_discovery_finds_new_mentions() {
        let mut document = document("Ann Lee signed.", &["Ann Lee"]);
        type_at(&mut document, 0, "Today ");
        assert_eq!(proposed(&document), ["Ann Lee"]);
        assert_eq!(document.review.candidates()[0].range, 6..13);
        let end = document.text.len();
        type_at(&mut document, end, " Ann Lee agreed.");
        assert!(document.review.awaiting_discovery());
        assert!(document.discover());
        assert!(!document.review.awaiting_discovery());
        assert_eq!(proposed(&document), ["Ann Lee", "Ann Lee"]);
        assert!(!document.discover());
        // An edit inside a proposal drops it; discovery may find it again.
        document.type_edit(8..9, "").unwrap();
        document.discover();
        assert_eq!(proposed(&document), ["Ann Lee"]);
    }
}
