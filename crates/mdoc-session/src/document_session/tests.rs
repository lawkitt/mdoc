//! A document on a phone through the calls the app makes, in a Vault of its
//! own in a temporary folder with an injected key.
use super::*;
use crate::{test_support::Scratch, vault::SharedFrom};

mod jobs;
mod leaving;
mod review;
mod saving;

const LETTER: &str = "Ann Lee met Bob Hart and Cy Moss.";

struct Phone {
    _scratch: Scratch,
    vault: Arc<Vault>,
}

impl Phone {
    fn new() -> Self {
        let scratch = Scratch::new();
        let vault = open_vault(&scratch);
        Self {
            _scratch: scratch,
            vault,
        }
    }

    fn session(&self) -> Arc<DocumentSession> {
        DocumentSession::new(self.vault.clone())
    }

    /// `text` read, not scanned.
    fn read(&self, text: &str) -> Arc<DocumentSession> {
        let session = self.session();
        session.import_text(text.into(), "Letter".into()).unwrap();
        session
    }

    /// `text` read and scanned, with `names` found, in `project`.
    fn scanned(&self, text: &str, names: &[&str], project: Option<&str>) -> Arc<DocumentSession> {
        let session = self.read(text);
        session.join_project(project.map(str::to_owned)).unwrap();
        propose(&session, names);
        session
    }

    fn reopened(&self, id: &str) -> Arc<DocumentSession> {
        let session = self.session();
        session.open_from_vault(id.into()).unwrap();
        session
    }

    fn stored(&self, id: &str) -> mdoc_vault::Document {
        self.vault.store().document(id).unwrap()
    }

    /// An answer to document `id`, as the user reads it.
    fn answer(&self, id: &str, reply: &str) -> String {
        let from = SharedFrom::Document { id: id.into() };
        self.vault.restore_text(from, reply.into()).unwrap().text
    }
}

fn open_vault(scratch: &Scratch) -> Arc<Vault> {
    let root = scratch.path().join("vault").display().to_string();
    Vault::open(root, vec![3; 32]).unwrap()
}

fn propose(session: &DocumentSession, names: &[&str]) -> ReviewSnapshot {
    let names = names.iter().map(|wording| ProposedName {
        wording: (*wording).into(),
        category: Category::Person,
    });
    let names = names.collect();
    session
        .review(ReviewAction::ProposeNames { names })
        .unwrap()
}

fn at(text: &str, words: &str) -> TextRange {
    let start = text.find(words).unwrap();
    TextRange::of(&(start..start + words.len()))
}

/// The id of the `nth` mention of `words`.
fn mention(session: &DocumentSession, words: &str, nth: usize) -> u64 {
    let mentions = session.snapshot().unwrap().mentions.into_iter();
    let mut these = mentions.filter(|one| one.original == words);
    these.nth(nth).unwrap().id
}

fn replace(session: &DocumentSession, words: &str) -> ReviewSnapshot {
    let mention = mention(session, words, 0);
    let scope = Scope::All;
    (session.review(ReviewAction::Replace { mention, scope })).unwrap()
}

fn type_at_end(session: &DocumentSession, text: &str) {
    let end = session.snapshot().unwrap().text.len();
    type_at(session, TextRange::of(&(end..end)), text).unwrap();
}

/// Typed in the text as it is now.
fn type_at(session: &DocumentSession, range: TextRange, text: &str) -> Result<Typed, CoreError> {
    let revision = session.snapshot().unwrap().text_revision;
    session.type_text(range, text.into(), revision)
}

fn identity(snapshot: &ReviewSnapshot, words: &str) -> String {
    let mut rows = snapshot.identities.iter();
    rows.find(|row| row.originals.iter().any(|one| one == words))
        .unwrap()
        .id
        .clone()
}
