//! Why a document can't leave for an AI, as an app says it, and the note that
//! goes before its text.
use super::{Is, OpenDocument, Why};
use mdoc_pii::{rules::Refused, wordings::InTextCause};
use mdoc_vault::{ObjectKind, VaultError};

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

impl OpenDocument {
    /// What an AI is told of the aliases, before the text.
    pub fn note(&self) -> String {
        let state = self.state();
        let mut places: Vec<_> = state.places.iter().map(|place| &place.range).collect();
        places.sort_by_key(|range| range.start);
        mdoc_pii::handoff::note_for(places.into_iter().map(|range| &state.text[range.clone()]))
    }

    /// Why it may not leave as it is, but for "exclude from AI".
    pub fn kept_back(&mut self) -> Option<NotReady> {
        if let Some(id) = self.known.unread().map(str::to_owned) {
            return Some(NotReady::Unreadable { id });
        }
        let refused = self.ready().err()?;
        self.not_ready(&Why::Refused(refused))
    }

    /// What `why` says of a copy for an AI; none for what is no matter of the
    /// document, such as a disk that is full.
    pub fn not_ready(&mut self, why: &Why) -> Option<NotReady> {
        let refused = match why {
            Why::Refused(refused) => *refused,
            Why::Vault(VaultError::ExcludedFromAi) => return Some(NotReady::ExcludedFromAi),
            Why::Vault(VaultError::Damaged {
                kind: ObjectKind::Document,
                id,
            }) => return Some(NotReady::Unreadable { id: id.clone() }),
            _ => return None,
        };
        self.asks();
        Some(match refused {
            Refused::NeedsScan => NotReady::NotScanned,
            Refused::Undecided => {
                let mentions = self.mentions();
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
                let mut mentions = self.mentions().into_iter();
                let kept = mentions.find(|one| one.is == Is::Kept);
                let wording = kept.and_then(|one| one.words).unwrap_or_default();
                NotReady::Kept { wording }
            }
            Refused::LabelSaysName(number) => match self.names().alias(number) {
                Some(alias) => NotReady::AliasIsAName { alias },
                None => {
                    let state = self.state();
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
