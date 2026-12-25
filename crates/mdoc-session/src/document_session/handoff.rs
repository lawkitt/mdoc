//! Copy for AI and Share: the text as it leaves for an AI, or why it may not,
//! and what it carries on record before it goes.
use super::{Document, DocumentSession, ReviewError, declined, no_document};
use crate::open::{Is, Undone, Why};
use mdoc_pii::{
    restore::InTextCause,
    rules::{Refused, Way},
};
use mdoc_vault::{ObjectKind, Vault as Store, VaultError};
use std::ops::Range;

/// What Copy for AI and Share send.
#[derive(Clone, Debug, PartialEq)]
pub struct HandOff {
    /// The alias-only note, then the document's text.
    pub text: String,
    /// The shared `.md` file's name, and so the share sheet's subject: a
    /// neutral "Document 3 – 2026-11-25.md", with nothing of the title, which
    /// may hold a name nobody reviewed (#1205).
    pub file_name: String,
}

/// Why a document may not leave for an AI.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotReady {
    /// Not all of it was looked through for names.
    NotScanned,
    /// This many names are still to decide, at `proposals` places that Replace
    /// all takes.
    Undecided { names: u64, proposals: u64 },
    /// `wording`, a known name, stands where no alias can take its place: the
    /// user changes the text there.
    ChangeInText { wording: String, cause: InTextCause },
    /// `wording` was kept, which a Project's document may not.
    Kept { wording: String },
    /// The label of `alias` is a word of a known name.
    AliasIsAName { alias: String },
    /// A name of the document is not among those stored.
    NameLost,
    /// Marked "exclude from AI", which only a computer changes.
    ExcludedFromAi,
    /// Document `id` of its Project can't be read, so nobody knows its names.
    Unreadable { id: String },
}

impl DocumentSession {
    /// Copy for AI and Share: the document's text as it leaves now, recorded
    /// first, or why it may not (`ReviewError::NotReady`).
    pub fn hand_off(&self) -> Result<HandOff, ReviewError> {
        self.make_record()?;
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let store = self.vault.store();
        let body = document.leaves(store, &Way::CopyForAi, None)?;
        let mut aliases: Vec<_> = document.open.state().places.iter().collect();
        aliases.sort_by_key(|place| place.range.start);
        let aliases = aliases.iter().map(|place| &body[place.range.clone()]);
        let text = mdoc_pii::handoff::note_for(aliases) + &body;
        let id = document.open.id().ok_or(ReviewError::NotFound)?;
        let file_name = store.share_name(id).map_err(crate::CoreError::from)?;
        Ok(HandOff {
            text,
            file_name: format!("{file_name}.md"),
        })
    }

    /// Why [`Self::hand_off`] would refuse now, as far as the document can
    /// tell; none before it is read, too.
    pub fn not_ready(&self) -> Option<NotReady> {
        let mut guard = self.lock_document();
        let document = guard.as_mut()?;
        if let Some(id) = document.open.id() {
            match self.vault.store().document(id) {
                Ok(record) if record.exclude_from_ai => return Some(NotReady::ExcludedFromAi),
                _ => {}
            }
        }
        let refused = document.open.ready().err()?;
        document.not_ready(refused)
    }
}

impl Document {
    /// The text, or `part` of it, as it leaves by `way`.
    pub(super) fn leaves(
        &mut self,
        store: &Store,
        way: &Way,
        part: Option<Range<usize>>,
    ) -> Result<String, ReviewError> {
        match self.open.let_out(store, way, part) {
            Ok(left) => {
                if !left.edits.is_empty() {
                    self.landed();
                }
                Ok(left.answer)
            }
            Err(Undone { why, followed }) => {
                self.took(&followed);
                let not_ready = match &why {
                    Why::Refused(refused) => self.not_ready(*refused),
                    Why::Vault(VaultError::ExcludedFromAi) => Some(NotReady::ExcludedFromAi),
                    Why::Vault(VaultError::Damaged {
                        kind: ObjectKind::Document,
                        id,
                    }) => Some(NotReady::Unreadable { id: id.clone() }),
                    _ => None,
                };
                Err(not_ready.map_or_else(|| declined(why), |why| ReviewError::NotReady { why }))
            }
        }
    }

    fn not_ready(&mut self, refused: Refused) -> Option<NotReady> {
        self.open.asks();
        Some(match refused {
            Refused::NeedsScan => NotReady::NotScanned,
            Refused::Undecided => {
                let mentions = self.open.mentions();
                let asked = mentions.iter().filter_map(|one| match &one.is {
                    Is::Asked(proposal) => Some((&one.who, proposal)),
                    _ => None,
                });
                let asked: Vec<_> = asked.collect();
                let all = asked.iter().map(|(_, one)| (*one).clone()).collect();
                let proposals = mdoc_pii::rules::Proposal::for_all(all).len() as u64;
                let blocked = asked.iter().all(|(_, one)| one.blocked.is_some());
                match asked.first() {
                    Some((_, first)) if blocked => NotReady::ChangeInText {
                        wording: first.words.clone(),
                        cause: first.blocked.unwrap_or(InTextCause::Other),
                    },
                    _ => {
                        let mut names: Vec<_> = asked.iter().map(|(who, _)| who).collect();
                        names.sort_by_key(|who| format!("{who:?}"));
                        names.dedup();
                        let names = names.len() as u64;
                        NotReady::Undecided { names, proposals }
                    }
                }
            }
            Refused::Kept => {
                let mut mentions = self.open.mentions().into_iter();
                let kept = mentions.find(|one| one.is == Is::Kept);
                let wording = kept.and_then(|one| one.words).unwrap_or_default();
                NotReady::Kept { wording }
            }
            Refused::LabelSaysName(number) => match self.open.names().alias(number) {
                Some(alias) => NotReady::AliasIsAName { alias },
                None => {
                    let state = self.open.state();
                    let place = state.places.iter().find(|place| place.number == number);
                    NotReady::ChangeInText {
                        wording: place.map_or_else(String::new, |place| {
                            state.text[place.range.clone()].to_owned()
                        }),
                        cause: InTextCause::Other,
                    }
                }
            },
            Refused::NameLost => NotReady::NameLost,
            _ => return None,
        })
    }
}
