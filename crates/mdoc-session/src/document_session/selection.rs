//! A selection the user copies by hand (#1209, ADR 0109 as amended): the
//! user's own copy, never blocked, but recorded as an exit. The core says what
//! it holds, for the copy menu and the clipboard's marking, and "Replace N and
//! copy" replaces its proposals as one undo step.
use super::{
    Document, DocumentSession, ReviewError, ReviewSnapshot, StepKind, line::Step, no_document, span,
};
use crate::{CoreError, open::Is, text::TextRange};
use mdoc_pii::rules::{Proposal, Way};
use std::ops::Range;

/// What a selection holds: its copy menu, and whether its copy is marked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SelectionCheck {
    /// Scanned and unchanged since, and nothing in it is asked about: Copy,
    /// unmarked.
    Clean,
    /// Scanned, not clean; its copy is marked. With `proposals`, "Replace
    /// N and copy" (N = `proposals`), then "Copy with names"; without,
    /// "Copy with names" alone.
    NotClean {
        /// Proposals in it or across its edges that Replace all takes.
        proposals: u64,
        /// A paragraph it touches changed since it was scanned.
        changed_since_scan: bool,
        /// Names still written out once those are replaced: a proposal the
        /// user decides alone, or in a Project a Keep.
        known_names: u64,
    },
    /// Nobody looked through the document: "Copy with names" alone, marked.
    NeverScanned,
}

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

fn meet(a: &Range<usize>, b: &Range<usize>) -> bool {
    a.start < b.end && b.start < a.end
}

impl DocumentSession {
    /// What `range` (UTF-8 offsets in the snapshot's text) holds. A range
    /// cutting into a word is checked as the whole word. Writes nothing.
    pub fn check_selection(&self, range: TextRange) -> Result<SelectionCheck, CoreError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let range = document.selection(range)?;
        let range = mdoc_pii::selection::whole_words(document.open.text(), range);
        if !document.open.is_looked_through() {
            return Ok(SelectionCheck::NeverScanned);
        }
        let mut asked = document.open.asks().to_vec();
        asked.retain(|one| meet(&one.range, &range));
        let all = asked.len();
        let proposals = Proposal::for_all(asked).len();
        let kept = match document.project() {
            Some(_) => (document.open.mentions().iter())
                .filter(|one| one.is == Is::Kept && meet(&one.range, &range))
                .count(),
            None => 0,
        };
        let label = usize::from(document.open.label_says(&range));
        let known_names = all - proposals + kept + label;
        let changed_since_scan = document.open.is_unscanned(&range);
        Ok(match proposals + known_names > 0 || changed_since_scan {
            true => SelectionCheck::NotClean {
                proposals: proposals as u64,
                changed_since_scan,
                known_names: known_names as u64,
            },
            false => SelectionCheck::Clean,
        })
    }

    /// "Replace N and copy": the proposals in `range` or across its edges
    /// replaced as Replace all replaces them, as one "Replace in selection"
    /// undo step (its subject the count). The other proposals stay.
    pub fn replace_selection(&self, range: TextRange) -> Result<SelectionReplaced, ReviewError> {
        self.make_record()?;
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let mut range = document.selection(range)?;
        for one in Proposal::for_all(document.open.asks().to_vec()) {
            if meet(&one.range, &range) {
                range = range.start.min(one.range.start)..range.end.max(one.range.end);
            }
        }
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
