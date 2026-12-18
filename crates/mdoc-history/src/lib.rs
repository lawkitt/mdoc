//! Generic source transactions and text-history identity. No host policy.
//! Kept free of dependencies so history-following models need no GUI toolkit.
#![forbid(unsafe_code)]
use std::ops::Range;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceEdit {
    pub range: Range<usize>,
    pub new_len: usize,
}

/// Text an edit wrote that was already in the source: a moved paragraph, a
/// duplicated row. What a host keeps about `from` holds for the copy too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copied {
    /// Where it was, in pre-operation coordinates.
    pub from: Range<usize>,
    /// Where the copy starts, in post-operation coordinates.
    pub to: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HistoryChange {
    pub before: u64,
    pub after: u64,
    /// Sorted edits in pre-operation coordinates; empty for undo/redo travel.
    pub edits: Vec<SourceEdit>,
    /// What `edits` moved or copied.
    pub copies: Vec<Copied>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorTransaction {
    pub revision: u64,
    pub changes: Vec<HistoryChange>,
    /// Current state and every state reachable through the editor's history.
    pub retained: Vec<u64>,
}

/// Derive exact destination ranges in the same ordered pass as a batch build.
pub fn inverse_edits(edits: &[SourceEdit]) -> Vec<SourceEdit> {
    let mut delta = 0isize;
    edits
        .iter()
        .map(|edit| {
            let start = edit.range.start.saturating_add_signed(delta);
            delta += edit.new_len as isize - edit.range.len() as isize;
            SourceEdit {
                range: start..start + edit.new_len,
                new_len: edit.range.len(),
            }
        })
        .collect()
}

/// Where an editor stands in its linear history: Undo reaches `undo` (oldest
/// first, nearest last), Redo reaches `redo` (nearest first).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HistoryPath {
    pub undo: Vec<u64>,
    pub current: u64,
    pub redo: Vec<u64>,
}

impl HistoryPath {
    /// The presses that reach `state`: negative for Undo, positive for Redo,
    /// zero when it is current, `None` when neither reaches it any more.
    pub fn steps_to(&self, state: u64) -> Option<isize> {
        if state == self.current {
            return Some(0);
        }
        if let Some(i) = self.undo.iter().rposition(|&s| s == state) {
            return Some(-((self.undo.len() - i) as isize));
        }
        self.redo
            .iter()
            .position(|&s| s == state)
            .map(|i| i as isize + 1)
    }
}
