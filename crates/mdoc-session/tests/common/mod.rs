//! A Vault's folder, and an editor beside an open document.
use mdoc_history::{Copied, EditorTransaction, HistoryChange, SourceEdit};
use mdoc_session::open::{Edit, Followed, OpenDocument};
use std::{
    ops::Range,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
};

/// A folder for a Vault, removed afterwards.
pub struct Folder(pub PathBuf);

impl Folder {
    pub fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        let name = format!("mdoc-walk-{}-{next}", std::process::id());
        Self(std::env::temp_dir().join(name))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// An editor's text and its history, as the apps' editors keep them.
#[derive(Default)]
pub struct Editor {
    pub text: String,
    pub at: u64,
    last: u64,
    pub undo: Vec<(u64, String)>,
    pub redo: Vec<(u64, String)>,
}

impl Editor {
    pub fn of(open: &OpenDocument) -> Self {
        Self {
            text: open.text().into(),
            ..Self::default()
        }
    }

    fn next(&mut self) -> u64 {
        self.last += 1;
        self.last
    }

    fn retained(&self) -> Vec<u64> {
        let other = self.undo.iter().chain(&self.redo).map(|(at, _)| *at);
        other.chain([self.at]).collect()
    }

    fn apply(&mut self, edits: &[Edit]) {
        for edit in edits.iter().rev() {
            self.text.replace_range(edit.range.clone(), &edit.new);
        }
    }

    /// An action's edits: a step where it changed the document.
    pub fn act(&mut self, open: &mut OpenDocument, edits: &[Edit], step: bool) {
        if step {
            self.undo.push((self.at, self.text.clone()));
            self.redo.clear();
        }
        self.apply(edits);
        if step || !edits.is_empty() {
            self.at = self.next();
            open.landed(self.at, &self.retained());
        }
    }

    /// What the document took over from others.
    pub fn took(&mut self, open: &mut OpenDocument, followed: &Followed) {
        self.act(open, &followed.edits, false);
        if followed.afresh {
            self.undo.clear();
            self.redo.clear();
            open.starts_at(self.at);
        }
    }

    pub fn typed(&mut self, open: &mut OpenDocument, range: Range<usize>, new: &str) {
        self.changed(open, &[(range, new.to_owned())], Vec::new());
    }

    /// Edits in order and apart, and what of them was in the text before.
    pub fn changed(
        &mut self,
        open: &mut OpenDocument,
        edits: &[(Range<usize>, String)],
        copies: Vec<Copied>,
    ) {
        self.undo.push((self.at, self.text.clone()));
        self.redo.clear();
        for (range, new) in edits.iter().rev() {
            self.text.replace_range(range.clone(), new);
        }
        let edits = edits.iter().map(|(range, new)| SourceEdit {
            range: range.clone(),
            new_len: new.len(),
        });
        let before = self.at;
        self.at = self.next();
        self.follow(open, before, edits.collect(), copies);
    }

    /// False when there is nothing to undo.
    pub fn travel(&mut self, open: &mut OpenDocument, undo: bool) -> bool {
        let (from, to) = match undo {
            true => (&mut self.undo, &mut self.redo),
            false => (&mut self.redo, &mut self.undo),
        };
        let Some((at, text)) = from.pop() else {
            return false;
        };
        let before = self.at;
        to.push((before, std::mem::replace(&mut self.text, text)));
        self.at = at;
        self.follow(open, before, Vec::new(), Vec::new());
        true
    }

    fn follow(
        &mut self,
        open: &mut OpenDocument,
        before: u64,
        edits: Vec<SourceEdit>,
        copies: Vec<Copied>,
    ) {
        let change = HistoryChange {
            before,
            after: self.at,
            edits,
            copies,
        };
        let transaction = EditorTransaction {
            revision: 0,
            changes: vec![change],
            retained: self.retained(),
        };
        let edits = open.typed(&transaction, &self.text).expect("typed");
        self.act(open, &edits, false);
    }
}
