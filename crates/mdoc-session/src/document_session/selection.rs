//! A selection the user copies by hand (#1209, ADR 0109 as amended): the
//! user's own copy, never blocked, but recorded as an exit. The core says what
//! it holds, for the copy menu and the clipboard's marking, and "Replace N and
//! copy" replaces its proposals as one undo step.
use super::{
    Document, DocumentSession, ReviewError, ReviewSnapshot, StepKind, line::Step, no_document, span,
};
pub use crate::open::SelectionCheck;
use crate::{CoreError, text::TextRange};
use mdoc_pii::rules::Way;
use std::ops::Range;

/// What `replace_selection` did.
#[derive(Clone, Debug, PartialEq)]
pub struct SelectionReplaced {
    pub snapshot: ReviewSnapshot,
    /// The selection in the snapshot's text, widened over a proposal
    /// across its edge so its alias is whole: what to copy, after asking
    /// `check_selection` of it again for the marking.
    pub range: TextRange,
    /// Proposals replaced; 0 made no undo step.
    pub replaced: u64,
}

/// A selection to put on the clipboard.
#[derive(Clone, Debug, PartialEq)]
pub struct HandCopy {
    pub text: String,
    /// Its copy is marked unless this is clean.
    pub check: SelectionCheck,
}

impl DocumentSession {
    /// What `range` (UTF-8 offsets in the snapshot's text) holds. A range
    /// cutting into a word is checked as the whole word. Writes nothing.
    pub fn check_selection(&self, range: TextRange) -> Result<SelectionCheck, CoreError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let range = document.selection(range)?;
        Ok(document.open.check_selection(range))
    }

    /// "Replace N and copy": the proposals in `range` or across its edges
    /// replaced as Replace all replaces them, as one "Replace in selection"
    /// undo step (its subject the count). The other proposals stay.
    pub fn replace_selection(&self, range: TextRange) -> Result<SelectionReplaced, ReviewError> {
        self.make_record()?;
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let range = document.selection(range)?;
        let range = document.open.with_whole_proposals(range);
        // The real words stay where they are.
        let real = document.open.real(&range);
        let replaced = document.act(
            self.vault.store(),
            |open, vault| open.replace_all(vault, Some(range)),
            |count, _| {
                let kind = StepKind::ReplaceSelection;
                Step::new(kind, count.to_string(), Some(real.clone()))
            },
        )?;
        Ok(SelectionReplaced {
            snapshot: document.snapshot(),
            range: TextRange::of(&document.open.shown(&real)),
            replaced: replaced as u64,
        })
    }

    /// The user copies `text`, which stands at `range`, by hand: what to put on
    /// the clipboard. What it carries is recorded first, so a reply to it reads
    /// its names; where that fails the copy goes all the same. None where the
    /// text there is another by now.
    pub fn copy_by_hand(&self, range: TextRange, text: String) -> Option<HandCopy> {
        let _ = self.make_record();
        let check = self.check_selection(range).ok()?;
        let mut guard = self.lock_document();
        let document = guard.as_mut()?;
        let range = document.selection(range).ok()?;
        if document.open.text()[range.clone()] != *text {
            return None;
        }
        let store = self.vault.store();
        let left = document.leaves(store, &Way::ByHand, Some(range));
        let text = left.unwrap_or(text);
        Some(HandCopy { text, check })
    }
}

impl Document {
    fn selection(&self, range: TextRange) -> Result<Range<usize>, CoreError> {
        let range = span(range);
        (self.open.text().get(range.clone()))
            .map(|_| range)
            .ok_or_else(|| CoreError::review("The selection is not in the text."))
    }
}
