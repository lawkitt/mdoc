//! What a tap on the review screen does, in one core call (refactor
//! grill Q12): `DocumentSession::review` takes the action by mention id
//! and returns the snapshot after it (`save_pending_into_vault` saves it),
//! so the app neither looks the mention up in a snapshot first nor
//! takes a second one. Its refusals are typed (`ReviewError`). Beside it:
//! Copy for AI's hand-off, which refuses while proposals are pending, and
//! what the session holds, read without a snapshot.
use super::{Document, DocumentSession, no_document, review::Scope, span};
use crate::{
    CoreError, ReviewError,
    document_session::{Category, DocumentPhase, ReviewSnapshot},
    review::{ONLY_ASKED, only_asked},
    text::TextRange,
};

/// One review action. Mentions are named by `Mention::id`, identities by
/// `IdentityRow::id`, their name's id.
#[derive(Clone, Debug, PartialEq)]
pub enum ReviewAction {
    Replace {
        mention: u64,
        scope: Scope,
    },
    Keep {
        mention: u64,
        scope: Scope,
    },
    /// Not a name: the mark, or every mark of its identity,
    /// comes off with no trace; replaced text returns first.
    NotAName {
        mention: u64,
        scope: Scope,
    },
    /// Every proposal, and applied aliases corrected.
    ReplaceAll,
    /// Selected text as a proposal of every exact repeat, in `category`
    /// unless the wording is proposed already; none: the core's guess.
    Mark {
        range: TextRange,
        category: Option<Category>,
    },
    /// Fix the words: the mention takes `words`, a range of its
    /// draft (`DocumentSession::fix_words_draft`, where a replaced mention
    /// shows its original); the new wording replaces the old one
    /// everywhere it fits, each mention keeping its own name; one whose name
    /// only mdoc told apart goes where a new find of the new wording goes.
    /// One undo step.
    FixWords {
        mention: u64,
        words: TextRange,
    },
    /// Selected text marked, then every mention of it replaced.
    ReplaceSelection {
        range: TextRange,
        category: Category,
    },
    /// An alias another identity has fails with `ReviewError::AliasTaken`;
    /// one another name of its door holds or held, with `AliasHeld`.
    Rename {
        mention: u64,
        scope: Scope,
        alias: String,
    },
    SetCategory {
        mention: u64,
        scope: Scope,
        category: Category,
    },
    SameAs {
        mention: u64,
        scope: Scope,
        target: String,
    },
    NewAlias {
        mention: u64,
    },
    /// The answer to `Mention::doubt`: its full name is the known person's
    /// (`same`), or a person's of its own.
    AnswerDoubt {
        mention: u64,
        same: bool,
    },
    SetOwner {
        identity: String,
        owner: Option<String>,
    },
    /// Same as… from a merge hint, or for a whole identity.
    Link {
        from: String,
        into: String,
    },
    DismissHint {
        from: String,
        into: String,
    },
    /// Names the app knows (the sample document's), proposed wherever they
    /// occur, longest first, as a scan's are: the document counts as
    /// scanned after.
    ProposeNames {
        names: Vec<ProposedName>,
    },
    Undo,
    Redo,
}

/// A wording to propose, and its category.
#[derive(Clone, Debug, PartialEq)]
pub struct ProposedName {
    pub wording: String,
    pub category: Category,
}

/// What Copy for AI and Share need from the session: its refusal while
/// proposals are pending, and the shared file's name. The text the apps
/// send is the Vault's checked text (`Vault::text_for_ai`), never `text`.
#[derive(Clone, Debug, PartialEq)]
pub struct HandOff {
    /// The alias-only note, then the session's text (`copy_for_ai`),
    /// unchecked against the Project's names: not what leaves.
    pub text: String,
    /// The shared `.md` file's name (`Vault::share_file_name`): a neutral
    /// "Document 3 – 2026-11-25.md", nothing of the title.
    pub file_name: String,
}

/// What the session holds, without a snapshot.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionInfo {
    pub title: String,
    /// Its record in the Vault, also when the first save made one and
    /// failed before its text was in it (#2040).
    pub vault_id: Option<String>,
    pub project_id: Option<String>,
    pub scanned: bool,
    pub phase: DocumentPhase,
    pub proposed: u64,
    /// How it began: a new document follows its first line, the sample
    /// restores.
    pub origin: super::DocumentOrigin,
}

/// What Hide name's callout or Fix the words' Hide «…» would hide: the
/// selection snapped to whole words and trimmed.
#[derive(Clone, Debug, PartialEq)]
pub struct WordsTarget {
    pub range: TextRange,
    pub wording: String,
    /// Hide as ›: a proposed wording's own category alone, else the core's
    /// guess first, then the others in picker order. Empty for Fix the
    /// words, which keeps the name's identity.
    pub categories: Vec<Category>,
}

/// What Fix the words shows while a name's words are fixed.
#[derive(Clone, Debug, PartialEq)]
pub struct FixWordsDraft {
    /// The review as it shows meanwhile: a replaced name has its original
    /// back in place of its alias, as a proposal; ranges index its text.
    pub snapshot: ReviewSnapshot,
    /// The name's words in `snapshot.text`: the handles start here.
    pub wording: TextRange,
    /// How far the handles reach: the paragraph or cell, up to Markdown
    /// formatting or another name's alias.
    pub bounds: TextRange,
}

/// Every occurrence of `wording` in `text` as UTF-8 byte ranges, left to
/// right without overlaps; NFC and NFD spellings match each other
/// (`mdoc_pii::view::occurrences`).
pub fn occurrences(text: String, wording: String) -> Vec<TextRange> {
    mdoc_pii::view::occurrences(&text, &wording)
        .iter()
        .map(TextRange::of)
        .collect()
}

impl DocumentSession {
    /// Apply `action`; the snapshot after. The change waits for
    /// `save_pending_into_vault`, which saves every action since the last
    /// save at once (the save follows the tap).
    pub fn review(&self, action: ReviewAction) -> Result<ReviewSnapshot, ReviewError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        document.apply(action)?;
        Ok(document.snapshot())
    }

    /// Hide name's callout for a selection outside any name: what it
    /// hides and the categories Hide as offers. Refused with the reason
    /// (nothing to hide, a cut through a name, Markdown formatting).
    pub fn hide_target(&self, range: TextRange) -> Result<WordsTarget, ReviewError> {
        let guard = self.lock_document();
        let document = guard.as_ref().ok_or_else(no_document)?;
        let (range, categories) = document.review.hide_target(span(range))?;
        Ok(WordsTarget {
            wording: document.review.text[range.clone()].to_owned(),
            range: TextRange::of(&range),
            categories: categories.into_iter().map(Into::into).collect(),
        })
    }

    /// Fix the words begins on `mention`: the review as it shows while its
    /// words are fixed, where the handles start and how far they reach.
    pub fn fix_words_draft(&self, mention: u64) -> Result<FixWordsDraft, ReviewError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let range = document.mention(mention)?;
        let draft = document.review.draft(&range)?;
        let bounds = super::review::ReviewText::words_bounds(&draft);
        let snapshot = super::snapshot::draft(document.snapshot(), &range, &draft);
        Ok(FixWordsDraft {
            snapshot,
            wording: TextRange::of(&draft.wording),
            bounds: TextRange::of(&bounds),
        })
    }

    /// Fix the words' Hide «…» for `words` of `mention`'s draft: the words
    /// it would take, or why it can't.
    pub fn fix_words_target(
        &self,
        mention: u64,
        words: TextRange,
    ) -> Result<WordsTarget, ReviewError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let range = document.mention(mention)?;
        let (draft, target) = document.review.words_target(&range, span(words))?;
        Ok(WordsTarget {
            wording: draft.text[target.clone()].to_owned(),
            range: TextRange::of(&target),
            categories: Vec::new(),
        })
    }

    /// The title, Project and phase; `None` before a document is read.
    pub fn info(&self) -> Option<SessionInfo> {
        let guard = self.lock_document();
        let document = guard.as_ref()?;
        let proposed = document.proposed();
        Some(SessionInfo {
            title: document.title.clone(),
            vault_id: (document.vault.as_ref()).and_then(|place| place.id.clone()),
            project_id: document.project().map(str::to_owned),
            scanned: document.scanned,
            phase: DocumentPhase::of(document.scanned, proposed),
            proposed,
            origin: document.origin,
        })
    }
}

/// Its text is unchecked, so only the bindings have it: `Vault::text_for_ai`
/// is what leaves.
#[cfg(any(test, feature = "bindings"))]
impl DocumentSession {
    /// Copy for AI and Share: refused while proposals are pending, and
    /// until the document is saved into `vault`, which names the file
    /// (`Vault::share_file_name`). The apps then send `Vault::text_for_ai`,
    /// not `HandOff::text`.
    pub fn hand_off(
        &self,
        vault: std::sync::Arc<crate::vault::Vault>,
    ) -> Result<HandOff, ReviewError> {
        let (text, id) = {
            let guard = self.lock_document();
            let document = guard.as_ref().ok_or_else(no_document)?;
            let count = document.proposed();
            #[cfg(test)]
            let count = if crate::exits::taken_out(crate::exits::Gate::HandOff) {
                0
            } else {
                count
            };
            if count > 0 {
                return Err(ReviewError::PendingProposals { count });
            }
            let id = (document.vault.as_ref()).and_then(|place| place.id.clone());
            (document.review.copy_for_ai(), id)
        };
        let id = id.ok_or_else(|| ReviewError::Refused {
            message: "Save the document into the Vault first.".into(),
        })?;
        Ok(HandOff {
            text,
            file_name: vault.share_file_name(id)?,
        })
    }
}

impl Document {
    /// Pending proposals, as the snapshot counts them.
    fn proposed(&self) -> u64 {
        self.review.counts().proposed
    }

    /// Whether a rename of the mention at `range` to `alias` is refused, as
    /// the names stand.
    fn rename_refused(
        &self,
        range: &std::ops::Range<usize>,
        scope: Scope,
        alias: &str,
    ) -> Result<(), ReviewError> {
        let own = (self.review.at(range)).and_then(|at| self.review.entity(&at));
        if let Some(identity) =
            (self.review.identity_with_alias(alias)).filter(|other| Some(*other) != own)
        {
            // Same as is no way to a name only a question is left of.
            if only_asked(&self.review.review, &self.review.text).contains(&identity) {
                return Err(CoreError::review(ONLY_ASKED).into());
            }
            let alias = alias.to_owned();
            let identity = self.review.name_ids().id(identity);
            return Err(ReviewError::AliasTaken { alias, identity });
        }
        if let Some(by) = self.review.alias_held_by(alias, own) {
            let alias = alias.to_owned();
            return Err(ReviewError::AliasHeld { alias, by });
        }
        match own.and_then(|id| self.review.rename_refusal(range, scope, id, alias)) {
            Some(why) => Err(CoreError::review(why).into()),
            None => Ok(()),
        }
    }

    /// The mention with id `id` now.
    fn mention(&mut self, id: u64) -> Result<std::ops::Range<usize>, ReviewError> {
        self.review.mention_range(id).ok_or(ReviewError::NotFound)
    }

    fn identity(&self, id: &str) -> Result<u64, ReviewError> {
        (self.review.identity_named(id)).ok_or(ReviewError::NotFound)
    }

    fn apply(&mut self, action: ReviewAction) -> Result<(), ReviewError> {
        use ReviewAction as A;
        // As the names are stored now: another handle may have forgotten,
        // merged or renamed one since this document last read them. Its text
        // follows later: the action's places are in the text as shown.
        let changed = self.review.read_names()?;
        // Refused before anything waiting is named: it changes no name.
        if let A::Rename {
            mention,
            scope,
            alias,
        } = &action
        {
            let range = self.mention(*mention)?;
            self.rename_refused(&range, *scope, alias.trim())?;
        }
        // What is still to decide is as the table has it before an action on
        // it; Undo and Redo reach a state already there. Followed only when
        // another handle changed it: an action refused changes nothing.
        if changed && !matches!(action, A::Undo | A::Redo) {
            self.review.follow_table();
        }
        let review = &mut self.review.review;
        match action {
            A::Undo | A::Redo => Ok(false),
            A::FixWords { .. } => review.bring_up_to_fix(),
            _ => review.bring_up(),
        }
        .map_err(CoreError::review)?;
        match action {
            A::Replace { mention, scope } => {
                let range = self.mention(mention)?;
                self.review.replace(range, scope)?;
            }
            A::Keep { mention, scope } => {
                let range = self.mention(mention)?;
                self.review.keep(range, scope)?;
            }
            A::NotAName { mention, scope } => {
                let range = self.mention(mention)?;
                self.review.not_a_name(range, scope)?;
            }
            A::ReplaceAll => self.review.replace_all()?,
            A::Mark { range, category } => {
                self.review
                    .add_selection(span(range), category.map(Into::into))?;
            }
            A::FixWords { mention, words } => {
                let range = self.mention(mention)?;
                self.review.fix_words(range, span(words))?;
            }
            A::ReplaceSelection { range, category } => {
                let selection = self
                    .review
                    .add_selection(span(range), Some(category.into()))?;
                let covering = self
                    .review
                    .mention_ranges()
                    .into_iter()
                    .find(|r| r.start <= selection.start && selection.end <= r.end);
                if let Some(mention) = covering {
                    self.review.replace(mention, Scope::All)?;
                }
            }
            A::Rename {
                mention,
                scope,
                alias,
            } => {
                let range = self.mention(mention)?;
                let alias = alias.trim();
                let own = self
                    .review
                    .at(&range)
                    .and_then(|at| self.review.entity(&at));
                if let Err(error) = self.review.rename(range, scope, alias) {
                    // The refused write read the table as stored: a name
                    // another handle gave the alias since holds it now
                    // (Decision 27).
                    return Err(match self.review.alias_held_by(alias, own) {
                        Some(by) => ReviewError::AliasHeld {
                            alias: alias.to_owned(),
                            by,
                        },
                        None => error.into(),
                    });
                }
            }
            A::SetCategory {
                mention,
                scope,
                category,
            } => {
                let range = self.mention(mention)?;
                self.review.set_category(range, scope, category.into())?;
            }
            A::SameAs {
                mention,
                scope,
                target,
            } => {
                let range = self.mention(mention)?;
                let target = self.identity(&target)?;
                self.review.same_as(range, scope, target)?;
            }
            A::NewAlias { mention } => {
                let range = self.mention(mention)?;
                self.review.new_alias(range)?;
            }
            A::AnswerDoubt { mention, same } => {
                let range = self.mention(mention)?;
                self.review.answer_doubt(range, same)?;
            }
            A::SetOwner { identity, owner } => {
                let identity = self.identity(&identity)?;
                let owner = owner.map(|id| self.identity(&id)).transpose()?;
                self.review.set_owner(identity, owner)?;
            }
            A::Link { from, into } => {
                let (from, into) = (self.identity(&from)?, self.identity(&into)?);
                self.review.link(from, into)?;
            }
            A::DismissHint { from, into } => self.review.dismiss_hint(&from, &into)?,
            A::ProposeNames { names } => self.propose(names)?,
            A::Undo => {
                self.review.undo();
            }
            A::Redo => {
                self.review.redo();
            }
        }
        Ok(())
    }

    /// `ReviewAction::ProposeNames`: longest wording first, so "Maya
    /// Bennett" wins over a shorter wording inside it.
    fn propose(&mut self, mut names: Vec<ProposedName>) -> Result<(), CoreError> {
        names.sort_by_key(|name| std::cmp::Reverse(name.wording.len()));
        let mut taken: Vec<std::ops::Range<usize>> = Vec::new();
        let mut detections = Vec::new();
        for name in &names {
            for range in mdoc_pii::view::occurrences(&self.review.text, &name.wording) {
                if taken
                    .iter()
                    .any(|t| t.start < range.end && range.start < t.end)
                {
                    continue;
                }
                taken.push(range.clone());
                detections.push(mdoc_pii::Detection {
                    range,
                    category: name.category.into(),
                    score: 1.,
                    recognizer: mdoc_pii::Recognizer::Model,
                });
            }
        }
        detections.sort_by_key(|d| d.range.start);
        self.ingest(detections)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vault::Vault;
    use crate::{document_session::MentionState, test_support::Scratch};
    use std::sync::Arc;

    fn names(names: &[(&str, Category)]) -> ReviewAction {
        ReviewAction::ProposeNames {
            names: names
                .iter()
                .map(|(wording, category)| ProposedName {
                    wording: (*wording).into(),
                    category: *category,
                })
                .collect(),
        }
    }

    fn session(text: &str, proposed: &[&str]) -> (Arc<DocumentSession>, ReviewSnapshot) {
        let session = DocumentSession::new();
        session.import_text(text.into(), "Letter".into()).unwrap();
        let people: Vec<_> = proposed.iter().map(|w| (*w, Category::Person)).collect();
        let snapshot = session.review(names(&people)).unwrap();
        (session, snapshot)
    }

    /// The id of the `nth` mention whose original is `wording`.
    fn id(snapshot: &ReviewSnapshot, wording: &str, nth: usize) -> u64 {
        snapshot
            .mentions
            .iter()
            .filter(|m| m.original == wording)
            .nth(nth)
            .unwrap()
            .id
    }

    fn ids(snapshot: &ReviewSnapshot) -> Vec<(u64, MentionState)> {
        snapshot.mentions.iter().map(|m| (m.id, m.state)).collect()
    }

    /// A mention keeps its id through Replace, Keep, edits elsewhere, Undo
    /// and Redo.
    #[test]
    fn mention_ids_survive_changes() {
        let (session, start) = session(
            "Ann Lee met Bob Hart. Ann Lee left.",
            &["Ann Lee", "Bob Hart"],
        );
        let (ann, bob, again) = (
            id(&start, "Ann Lee", 0),
            id(&start, "Bob Hart", 0),
            id(&start, "Ann Lee", 1),
        );
        let replaced = session
            .review(ReviewAction::Replace {
                mention: ann,
                scope: Scope::This,
            })
            .unwrap();
        assert_eq!(replaced.text, "PERSON_1 met Bob Hart. Ann Lee left.");
        assert_eq!(
            ids(&replaced),
            [
                (ann, MentionState::Replaced),
                (bob, MentionState::Proposed),
                (again, MentionState::Proposed)
            ]
        );
        let kept = session
            .review(ReviewAction::Keep {
                mention: bob,
                scope: Scope::All,
            })
            .unwrap();
        assert_eq!(id(&kept, "Bob Hart", 0), bob);
        let all = session.review(ReviewAction::ReplaceAll).unwrap();
        assert_eq!(all.text, "PERSON_1 met Bob Hart. PERSON_1 left.");
        assert_eq!(id(&all, "Ann Lee", 1), again);
        let undone = session.review(ReviewAction::Undo).unwrap();
        assert_eq!(ids(&undone), ids(&kept));
        let undone = session.review(ReviewAction::Undo).unwrap();
        assert_eq!(ids(&undone), ids(&replaced));
        session.review(ReviewAction::Redo).unwrap();
        assert_eq!(ids(&session.review(ReviewAction::Redo).unwrap()), ids(&all));
        assert!(matches!(
            session.review(ReviewAction::Keep {
                mention: 999,
                scope: Scope::This
            }),
            Err(ReviewError::NotFound)
        ));
    }

    /// Sample names: longest first, NFC and NFD spellings alike.
    #[test]
    fn proposed_names_are_found_in_either_normal_form() {
        let text = "Zoe\u{308} Lane met Maya Bennett.";
        let (_, snapshot) = session(text, &["Zo\u{eb} Lane", "Bennett", "Maya Bennett"]);
        let originals: Vec<_> = snapshot
            .mentions
            .iter()
            .map(|m| m.original.as_str())
            .collect();
        assert_eq!(originals, ["Zoe\u{308} Lane", "Maya Bennett"]);
        assert_eq!(
            occurrences(text.into(), "Zo\u{eb}".into()),
            [TextRange { start: 0, end: 5 }]
        );
    }

    #[test]
    fn rename_to_a_taken_alias_names_its_identity() {
        let (session, start) = session("Ann Lee met Bob Hart.", &["Ann Lee", "Bob Hart"]);
        let bob = start
            .identities
            .iter()
            .find(|i| i.alias == "PERSON_2")
            .unwrap()
            .id
            .clone();
        let rename = |alias: &str| ReviewAction::Rename {
            mention: id(&start, "Ann Lee", 0),
            scope: Scope::All,
            alias: alias.into(),
        };
        match session.review(rename(" PERSON_2 ")) {
            Err(ReviewError::AliasTaken { alias, identity }) => {
                assert_eq!((alias.as_str(), identity), ("PERSON_2", bob));
            }
            other => panic!("{other:?}"),
        }
        assert!(matches!(
            session.review(rename("not an alias")),
            Err(ReviewError::Refused { .. })
        ));
        let renamed = session.review(rename("CLIENT")).unwrap();
        assert!(renamed.identities.iter().any(|i| i.alias == "CLIENT"));
        // Its own alias again is no refusal.
        session.review(rename("CLIENT")).unwrap();
        // One another name held before is refused and names it (Decision
        // 27); its own earlier alias is not.
        session.review(rename("WITNESS")).unwrap();
        let rename_bob = |alias: &str| ReviewAction::Rename {
            mention: id(&start, "Bob Hart", 0),
            scope: Scope::All,
            alias: alias.into(),
        };
        match session.review(rename_bob("CLIENT")) {
            Err(ReviewError::AliasHeld { alias, by }) => {
                assert_eq!(alias, "CLIENT");
                assert!(!by.is_empty(), "the name that held it");
            }
            other => panic!("{other:?}"),
        }
        session.review(rename("CLIENT")).unwrap();
    }

    /// #2028, #2030: a step that changes the text and lifts a Keep or a Not
    /// a name puts it back over its own words on Undo.
    #[test]
    fn undo_puts_a_lifted_mark_back_where_it_was() {
        let keep = |mention| ReviewAction::Keep {
            mention,
            scope: Scope::This,
        };
        let text = "Anna Petrova met Ray. Petrova sat.";
        let (session, start) = session(text, &["Anna Petrova", "Petrova"]);
        session.review(keep(id(&start, "Petrova", 0))).unwrap();
        let before = session.review(ReviewAction::ReplaceAll).unwrap();
        assert_eq!(before.text, "PERSON_1 met Ray. Petrova sat.");
        let not = ReviewAction::NotAName {
            mention: id(&before, "Petrova", 0),
            scope: Scope::All,
        };
        assert_ne!(session.review(not).unwrap().text, before.text);
        let undone = session.review(ReviewAction::Undo).unwrap();
        assert_eq!(undone.text, before.text);
        let marks = |s: &ReviewSnapshot| -> Vec<_> {
            s.mentions.iter().map(|m| (m.range, m.state)).collect()
        };
        assert_eq!(marks(&undone), marks(&before));
    }

    /// Fix the words on a replaced name: the draft shows its original as a
    /// proposal, the handles' reach stops at the line's end, and the action
    /// keeps it replaced under its alias, as one step the toast names.
    #[test]
    fn fix_the_words_runs_from_the_draft() {
        let text = "Mr Ann Lee signed.\nMr Ann Lee paid.";
        let (session, start) = session(text, &["Mr Ann Lee"]);
        let replaced = session.review(ReviewAction::ReplaceAll).unwrap();
        assert_eq!(replaced.text, "PERSON_1 signed.\nPERSON_1 paid.");
        let mention = id(&replaced, "Mr Ann Lee", 0);
        assert_eq!(mention, id(&start, "Mr Ann Lee", 0));
        let draft = session.fix_words_draft(mention).unwrap();
        assert_eq!(draft.snapshot.text, "Mr Ann Lee signed.\nPERSON_1 paid.");
        assert_ne!(draft.snapshot.text_revision, replaced.text_revision);
        let shown = &draft.snapshot.mentions;
        assert_eq!(
            (shown[0].range, shown[0].state),
            (draft.wording, MentionState::Proposed)
        );
        assert_eq!(shown[1].range, TextRange { start: 19, end: 27 });
        assert_eq!(draft.bounds, TextRange { start: 0, end: 18 });
        // Hide «…» names the words the handles hold, trimmed.
        let words = TextRange { start: 2, end: 17 };
        let target = session.fix_words_target(mention, words).unwrap();
        assert_eq!(target.wording, "Ann Lee signed");
        let words = TextRange { start: 3, end: 10 };
        let fixed = session
            .review(ReviewAction::FixWords { mention, words })
            .unwrap();
        assert_eq!(fixed.text, "Mr PERSON_1 signed.\nMr PERSON_1 paid.");
        let step = fixed.undo_step.unwrap();
        assert_eq!(step.label, "Fix the words · Ann Lee");
        assert_eq!(step.range, Some(TextRange { start: 3, end: 11 }));
        assert_eq!(fixed.identities.len(), 1);
        // The narrowing corrected the name's old wording (#1717):
        // restore puts back the new words, and the row lists them alone.
        assert_eq!(fixed.identities[0].originals, ["Ann Lee"]);
        let restore = |reply: &str| session.table_reads(reply.into()).unwrap().text;
        assert_eq!(restore("Mr PERSON_1 paid."), "Mr Ann Lee paid.");
        // Undo brings the old wording back.
        let undone = session.review(ReviewAction::Undo).unwrap();
        assert_eq!(undone.text, replaced.text);
        assert_eq!(undone.identities[0].originals, ["Mr Ann Lee"]);
        assert_eq!(restore("PERSON_1 paid."), "Mr Ann Lee paid.");
        let redone = session.review(ReviewAction::Redo).unwrap();
        assert_eq!(redone.identities[0].originals, ["Ann Lee"]);
        assert_eq!(restore("Mr PERSON_1 paid."), "Mr Ann Lee paid.");
    }

    /// Scanned is kept with the document: a scan that found nothing reopens
    /// as scanned, and a document never scanned as unscanned whatever its
    /// mentions; a rename keeps it.
    #[test]
    fn scanned_is_kept_with_the_document() {
        let scratch = Scratch::new();
        let vault = Vault::open(scratch.path().display().to_string(), vec![3; 32]).unwrap();
        let reopened = |id: &str| {
            DocumentSession::new()
                .open_from_vault(vault.clone(), id.into())
                .unwrap()
        };
        let empty = DocumentSession::new();
        empty
            .import_text("Nothing here.".into(), "Empty".into())
            .unwrap();
        empty
            .review(names(&[("Ann Lee", Category::Person)]))
            .unwrap();
        let empty = empty.save_into_vault(vault.clone()).unwrap().id;
        let again = reopened(&empty);
        assert!(again.scanned);
        assert_eq!(again.phase, DocumentPhase::Ready);
        let marked = DocumentSession::new();
        let text = marked
            .import_text("Ann Lee wrote.".into(), "Marked".into())
            .unwrap();
        let range = TextRange { start: 0, end: 7 };
        assert_eq!(&text.text[..7], "Ann Lee");
        marked
            .review(ReviewAction::ReplaceSelection {
                range,
                category: Category::Person,
            })
            .unwrap();
        let marked = marked.save_into_vault(vault.clone()).unwrap().id;
        let again = reopened(&marked);
        assert!(!again.scanned && !again.mentions.is_empty());
        vault
            .rename_document(empty.clone(), "Renamed".into())
            .unwrap();
        assert!(reopened(&empty).scanned);
    }
}
