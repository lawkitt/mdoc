//! Undo and Redo on a phone, where the session is the editor: the texts that
//! can be reached and what each step did. Who stood at each place is
//! [`OpenDocument`](crate::open::OpenDocument)'s to know.
use super::{Document, typing::Run};
use crate::open::Followed;
use mdoc_history::{EditorTransaction, HistoryChange};
use std::ops::Range;

/// As desktop's editor.
const STEPS: usize = 256;
/// A long document keeps fewer steps: each has its whole text.
const BYTES: usize = 32 << 20;

/// What one undo step did, for the toast that names it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StepKind {
    /// Replace, of one mention or of all of its name.
    Replace,
    /// Keep, of one mention or of all of its name.
    Keep,
    /// Replace all: every proposal in the document.
    ReplaceAll,
    /// A selection marked as a proposal.
    Mark,
    /// Replace in selection: the proposals in a selection copied by hand
    /// ("Replace N and copy").
    ReplaceSelection,
    Rename,
    Category,
    /// Same as…: a mention, or all of its name, given to another name.
    SameAs,
    /// A mention split off under an alias of its own.
    NewAlias,
    /// A run of typing in edit mode, coalesced as desktop's editor coalesces
    /// it.
    Typing,
    /// One edit-mode command: a toolbar or formatting-keyboard button, a
    /// hardware shortcut or the link sheet.
    Formatting,
    /// Fix the words: which words are the name's.
    FixWords,
    /// Not a name: marks taken off.
    NotAName,
}

impl StepKind {
    fn label(self) -> &'static str {
        match self {
            Self::Replace => "Replace",
            Self::Keep => "Keep",
            Self::ReplaceAll => "Replace all",
            Self::Mark => "Mark",
            Self::ReplaceSelection => "Replace in selection",
            Self::Rename => "Rename",
            Self::Category => "Category",
            Self::SameAs => "Same as",
            Self::NewAlias => "New alias",
            Self::Typing => "Typing",
            Self::Formatting => "Formatting",
            Self::FixWords => "Fix the words",
            Self::NotAName => "Not a name",
        }
    }
}

/// One undo step: what it did and where.
#[derive(Clone, Debug)]
pub(super) struct Step {
    pub kind: StepKind,
    /// What the toast names: a wording, an alias, a category or a count.
    pub subject: String,
    /// Where it acted, in the real words, which no decision changes.
    pub at: Option<Range<usize>>,
    /// Which of the session's steps it is, from 1.
    pub id: u64,
}

impl Step {
    pub fn new(kind: StepKind, subject: impl Into<String>, at: Option<Range<usize>>) -> Self {
        Self {
            kind,
            subject: subject.into(),
            at,
            id: 0,
        }
    }

    /// "Replace · Riverside Holdings"; the kind alone without a subject.
    pub fn label(&self) -> String {
        match self.subject.as_str() {
            "" => self.kind.label().to_owned(),
            subject => format!("{} · {subject}", self.kind.label()),
        }
    }
}

/// A state that Undo or Redo reaches, and the step between it and the next one
/// to the current state.
struct Reached {
    state: u64,
    text: String,
    step: Step,
}

/// The line of states, the current one between `undo` and `redo`.
#[derive(Default)]
pub(super) struct Line {
    at: u64,
    last: u64,
    steps: u64,
    undo: Vec<Reached>,
    redo: Vec<Reached>,
    pub run: Run,
}

impl Line {
    pub fn undo_step(&self) -> Option<&Step> {
        self.undo.last().map(|reached| &reached.step)
    }

    pub fn redo_step(&self) -> Option<&Step> {
        self.redo.last().map(|reached| &reached.step)
    }

    fn retained(&self) -> Vec<u64> {
        let reached = self.undo.iter().chain(&self.redo);
        reached.map(|one| one.state).chain([self.at]).collect()
    }

    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    /// `step` left the current state, which had `text`.
    fn leave(&mut self, text: String, mut step: Step) {
        self.steps += 1;
        step.id = self.steps;
        self.redo.clear();
        self.undo.push(Reached {
            state: self.at,
            text,
            step,
        });
        let mut bytes = 0;
        let kept = (self.undo.iter().rev().take(STEPS))
            .take_while(|one| {
                bytes += one.text.len();
                bytes <= BYTES
            })
            .count();
        self.undo.drain(..self.undo.len() - kept.max(1));
    }
}

/// The change from state `before` to `after`.
fn transaction(
    before: u64,
    after: u64,
    edits: Vec<mdoc_history::SourceEdit>,
    retained: Vec<u64>,
) -> EditorTransaction {
    EditorTransaction {
        revision: 0,
        changes: vec![HistoryChange {
            before,
            after,
            edits,
            copies: Vec::new(),
        }],
        retained,
    }
}

impl Document {
    /// The user's action changed the document, whose text was `before`.
    pub(super) fn stepped(&mut self, before: String, step: Step) {
        self.line.leave(before, step);
        self.line.run = Run::None;
        self.landed();
    }

    /// The text changed outside of Undo, as when somebody is renamed.
    pub(super) fn landed(&mut self) {
        self.line.at = self.line.next();
        let retained = self.line.retained();
        self.open.landed(self.line.at, &retained);
    }

    /// The document took `followed` over from others.
    pub(super) fn took(&mut self, followed: &Followed) {
        if followed.afresh {
            self.start_afresh();
        } else if !followed.edits.is_empty() {
            self.landed();
        }
    }

    /// Undo starts here: the document was read anew.
    pub(super) fn start_afresh(&mut self) {
        let at = self.line.next();
        self.line = Line {
            at,
            last: at,
            steps: self.line.steps,
            ..Line::default()
        };
        self.open.starts_at(at);
    }

    /// Undo or Redo. Nothing where there is no step.
    pub(super) fn travel(&mut self, back: bool) -> Result<(), super::ReviewError> {
        let line = &self.line;
        let from = if back { &line.undo } else { &line.redo };
        let Some(there) = from.last() else {
            return Ok(());
        };
        let before = self.open.text().to_owned();
        let change = transaction(line.at, there.state, Vec::new(), line.retained());
        let edits = (self.open.typed(&change, &there.text)).map_err(super::refused)?;
        let line = &mut self.line;
        let (from, to) = match back {
            true => (&mut line.undo, &mut line.redo),
            false => (&mut line.redo, &mut line.undo),
        };
        if let Some(there) = from.pop() {
            to.push(Reached {
                state: std::mem::replace(&mut line.at, there.state),
                text: before,
                step: there.step,
            });
        }
        line.run = Run::None;
        if !edits.is_empty() {
            self.landed();
        }
        Ok(())
    }

    /// The user typed `edits` into the text, which is `text` now: a step of
    /// its own, or part of the last one where `goes_on`. The edits left to
    /// make in it, as [`OpenDocument::typed`](crate::open::OpenDocument::typed)
    /// gives them.
    pub(super) fn typed(
        &mut self,
        edits: Vec<mdoc_history::SourceEdit>,
        text: &str,
        kind: StepKind,
        goes_on: bool,
    ) -> Result<Vec<crate::open::Edit>, super::CoreError> {
        let before = (!goes_on).then(|| self.open.text().to_owned());
        let (at, next) = (self.line.at, self.line.last + 1);
        let mut retained: Vec<u64> = self.line.undo.iter().map(|one| one.state).collect();
        retained.extend(before.is_some().then_some(at).into_iter().chain([next]));
        let left = (self
            .open
            .typed(&transaction(at, next, edits, retained), text))
        .map_err(super::refused)?;
        if let Some(before) = before {
            self.line.leave(before, Step::new(kind, "", None));
        }
        self.line.at = self.line.next();
        if !left.is_empty() {
            self.landed();
        }
        Ok(left)
    }

    /// Whether the next edit may join the last step: it is typing, and nothing
    /// was undone since.
    pub(super) fn is_typing(&self) -> bool {
        self.line.redo.is_empty()
            && (self.line.undo_step()).is_some_and(|step| step.kind == StepKind::Typing)
    }
}
