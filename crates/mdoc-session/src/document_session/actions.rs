//! What a tap on the review screen does, in one core call:
//! `DocumentSession::review` takes the action by mention id, stores what it
//! did in one commit of the Vault and returns the snapshot after it, so the
//! app neither looks the mention up in a snapshot first nor takes a second
//! one. Beside it, what the session holds, read without a snapshot.
use super::{
    Category, CategoryChoice, ChangeInText, CoreError, Document, DocumentPhase, DocumentSession,
    NotReady, ReviewError, ReviewSnapshot, StepKind, declined,
    line::Step,
    no_document,
    snapshot::{mention_id, spot_of, who_of},
    span,
};
use crate::{
    open::{Choice, Done, Is, Mention, OpenDocument, Reach, Undone, Who, Whom},
    text::TextRange,
};
use mdoc_pii::rules::Number;
use mdoc_vault::Vault as Store;

/// Which mentions an action applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// This one.
    This,
    /// All of its name.
    All,
}

/// One review action. Mentions are named by `Mention::id`, identities by
/// `IdentityRow::id`.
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
    /// Not a name: the mark, or every mark of its identity, comes off with no
    /// trace; replaced text returns first.
    NotAName {
        mention: u64,
        scope: Scope,
    },
    /// Every proposal, but for a known name that may be an ordinary word or
    /// an amount where it stands, and one that no alias can replace.
    ReplaceAll,
    /// Selected text as a proposal, wherever else it stands too; no
    /// `category`: the core's guess.
    Mark {
        range: TextRange,
        category: Option<Category>,
    },
    /// Fix the words: the mention takes `words`, a range of its draft
    /// (`DocumentSession::fix_words_draft`, where a replaced mention shows its
    /// original).
    FixWords {
        mention: u64,
        words: TextRange,
    },
    /// The label before the name's number.
    Rename {
        mention: u64,
        scope: Scope,
        label: String,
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
    /// Belongs to…: `owner`, a person or organization, owns contact or
    /// identifier `identity`; `None` clears it.
    SetOwner {
        identity: String,
        owner: Option<String>,
    },
    /// Same as… from a merge hint, or for whole identities: one step.
    Link {
        from: Vec<String>,
        into: String,
    },
    /// The mention's own name, which was combined into another, is itself
    /// again (`Mention::joined`).
    Separate {
        mention: u64,
    },
    /// × on a merge hint: hidden from now on, in the document's Project too.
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

fn choice(mention: u64, scope: Scope) -> Choice {
    Choice {
        at: spot_of(mention),
        reach: match scope {
            Scope::This => Reach::This,
            Scope::All => Reach::All,
        },
    }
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
    /// Apply `action`; the snapshot after. It is stored when this returns. A
    /// document that has no record yet gets one first.
    pub fn review(&self, action: ReviewAction) -> Result<ReviewSnapshot, ReviewError> {
        if let ReviewAction::ProposeNames { names } = action {
            return Ok(self.propose(names)?);
        }
        self.make_record()?;
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let words = document.words_of(&action);
        let done = document.apply(self.vault.store(), action);
        done.map_err(|error| match (error, words) {
            (
                ReviewError::NotReady {
                    why: NotReady::ChangeInText { cause, .. },
                },
                Some(wording),
            ) => ReviewError::NotReady {
                why: NotReady::ChangeInText { wording, cause },
            },
            (error, _) => error,
        })?;
        Ok(document.snapshot())
    }

    /// `ReviewAction::ProposeNames`: longest wording first, so "Maya
    /// Bennett" wins over a shorter wording inside it.
    fn propose(&self, mut names: Vec<ProposedName>) -> Result<ReviewSnapshot, CoreError> {
        names.sort_by_key(|name| std::cmp::Reverse(name.wording.len()));
        let mut found: Vec<mdoc_pii::Detection> = Vec::new();
        let text = self.read_document(|document| document.open.text().to_owned())?;
        for name in &names {
            for range in mdoc_pii::view::occurrences(&text, &name.wording) {
                let meets = |one: &mdoc_pii::Detection| {
                    one.range.start < range.end && range.start < one.range.end
                };
                if !found.iter().any(meets) {
                    found.push(super::detection(range, name.category, 1.));
                }
            }
        }
        found.sort_by_key(|one| one.range.start);
        self.take_all(found)
    }

    /// How many places Keep and Not a name on `mention` change in `scope`: of
    /// all of a name only the same words.
    pub fn leaves(&self, mention: u64, scope: Scope) -> Result<u32, ReviewError> {
        let guard = self.lock_document();
        let document = guard.as_ref().ok_or_else(no_document)?;
        let places = document.open.left_with(choice(mention, scope)).len();
        Ok(u32::try_from(places).unwrap_or(u32::MAX))
    }

    /// The category menu for `mention` in `scope`: every category with the
    /// alias choosing it gives.
    pub fn category_choices(
        &self,
        mention: u64,
        scope: Scope,
    ) -> Result<Vec<CategoryChoice>, ReviewError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        let one = document.mention(mention)?;
        let known = match (&one.who, scope) {
            (Who::Known(number), Scope::All) => {
                let names = document.open.names();
                names.get(names.root(*number)).map(|name| (*number, name))
            }
            _ => None,
        };
        let alias = |category: mdoc_pii::Category| match known {
            // A label the user chose stays.
            Some((_, name)) if name.label != name.category.token() => None,
            Some((number, _)) => Some(format!("{}_{number}", category.token())),
            None => Some(category.token().to_owned()),
        };
        let choice = |category: mdoc_pii::Category| CategoryChoice {
            category: category.into(),
            current: category == one.category,
            alias: alias(category).filter(|_| category != one.category),
        };
        Ok(mdoc_pii::Category::ALL.into_iter().map(choice).collect())
    }

    /// The alias that `ReviewAction::Rename` would give, or why it would
    /// refuse. Nothing changes. A document that has no record yet can't say:
    /// its names get their numbers with it.
    pub fn renamed(
        &self,
        mention: u64,
        scope: Scope,
        label: String,
    ) -> Result<String, ReviewError> {
        let mut guard = self.lock_document();
        let document = guard.as_mut().ok_or_else(no_document)?;
        document.open.asks();
        let renamed = (document.open).renamed(self.vault.store(), choice(mention, scope), &label);
        renamed.map_err(declined)
    }

    /// The title, Project and phase; `None` before a document is read.
    pub fn info(&self) -> Option<SessionInfo> {
        let mut guard = self.lock_document();
        let document = guard.as_mut()?;
        let proposed = document.open.asks().len() as u64;
        let scanned = document.open.is_looked_through();
        Some(SessionInfo {
            title: document.title.clone(),
            vault_id: document.open.id().map(str::to_owned),
            project_id: document.project().map(str::to_owned),
            scanned,
            phase: DocumentPhase::of(scanned, proposed),
            proposed,
            origin: document.origin,
        })
    }
}

impl Document {
    /// The mention with id `id` now.
    pub(super) fn mention(&mut self, id: u64) -> Result<Mention, ReviewError> {
        self.open.asks();
        let mentions = self.open.mentions().into_iter();
        (mentions.into_iter())
            .find(|one| mention_id(one.at) == id)
            .ok_or(ReviewError::NotFound)
    }

    /// The words that `action` gives an alias.
    fn words_of(&mut self, action: &ReviewAction) -> Option<String> {
        use ReviewAction as A;
        match action {
            A::FixWords { words, .. } => Some(self.open.text().get(span(*words))?.to_owned()),
            A::NewAlias { mention }
            | A::Rename { mention, .. }
            | A::SetCategory { mention, .. }
            | A::SameAs { mention, .. } => self.mention(*mention).ok()?.words,
            _ => None,
        }
    }

    /// One thing the user does: `action`, and the step that Undo has of it.
    pub(super) fn act<T>(
        &mut self,
        store: &Store,
        action: impl FnOnce(&mut OpenDocument, Option<&Store>) -> Result<Done<T>, Undone>,
        step: impl FnOnce(&T, &OpenDocument) -> Step,
    ) -> Result<T, ReviewError> {
        let before = self.open.text().to_owned();
        let done = action(&mut self.open, Some(store));
        let done = self.did(done)?;
        if done.step {
            let step = step(&done.answer, &self.open);
            self.stepped(before, step);
        }
        Ok(done.answer)
    }

    /// What an action did, or why it wasn't done; what the document took over
    /// from others is in the snapshots from now on.
    pub(super) fn did<T>(&mut self, did: Result<Done<T>, Undone>) -> Result<Done<T>, ReviewError> {
        match did {
            Ok(done) => {
                self.refused = None;
                if !done.step && !done.edits.is_empty() {
                    self.landed();
                }
                Ok(done)
            }
            Err(undone) => {
                self.took(&undone.followed);
                Err(declined(undone.why))
            }
        }
    }

    fn apply(&mut self, store: &Store, action: ReviewAction) -> Result<(), ReviewError> {
        use ReviewAction as A;
        match action {
            A::Replace { mention, scope } => {
                let one = self.mention(mention)?;
                let step = by_words(StepKind::Replace, &one);
                let choice = choice(mention, scope);
                self.act(
                    store,
                    |open, vault| open.replace(vault, choice),
                    |(), _| step,
                )?;
                self.open.asks();
                let left = self.open.mentions().into_iter();
                let mut left = left.filter(|left| left.at == one.at || left.who == one.who);
                self.refused = left.find_map(|left| left_in_text(&left));
            }
            A::Keep { mention, scope } => {
                let step = by_words(StepKind::Keep, &self.mention(mention)?);
                let choice = choice(mention, scope);
                self.act(
                    store,
                    |open, vault| open.leave(vault, choice, false),
                    |(), _| step,
                )?;
            }
            A::NotAName { mention, scope } => {
                let step = by_words(StepKind::NotAName, &self.mention(mention)?);
                let choice = choice(mention, scope);
                self.act(
                    store,
                    |open, vault| open.leave(vault, choice, true),
                    |(), _| step,
                )?;
            }
            A::ReplaceAll => {
                self.act(
                    store,
                    |open, vault| open.replace_all(vault, None),
                    |count, _| Step::new(StepKind::ReplaceAll, count.to_string(), None),
                )?;
                self.open.asks();
                self.refused = self.open.mentions().iter().find_map(left_in_text);
            }
            A::Mark { range, category } => {
                let text = self.open.text();
                let range = (self.open.words_to_mark(span(range)))
                    .map_err(|message| ReviewError::Refused { message })?;
                let category = category
                    .map_or_else(|| self.open.guess_category(text, range.clone()), Into::into);
                let step = Step::new(
                    StepKind::Mark,
                    &text[range.clone()],
                    Some(self.open.real(&range)),
                );
                self.act(
                    store,
                    |open, vault| open.point(vault, range, category),
                    |(), _| step,
                )?;
            }
            A::FixWords { mention, words } => {
                let one = self.mention(mention)?;
                let Some((words, real)) = self.fixed_words(&one, span(words))? else {
                    return Ok(());
                };
                let step = Step::new(StepKind::FixWords, words, Some(real.clone()));
                self.act(
                    store,
                    |open, vault| open.fix_words(vault, one.at, real),
                    |(), _| step,
                )?;
            }
            A::Rename {
                mention,
                scope,
                label,
            } => {
                let one = self.mention(mention)?;
                let choice = choice(mention, scope);
                self.act(
                    store,
                    |open, vault| open.rename(vault, choice, label.trim()),
                    |number, open| by_alias(StepKind::Rename, &one, *number, open),
                )?;
            }
            A::SetCategory {
                mention,
                scope,
                category,
            } => {
                let one = self.mention(mention)?;
                let choice = choice(mention, scope);
                let category = mdoc_pii::Category::from(category);
                let step = Step::new(StepKind::Category, category.label(), Some(place(&one)));
                self.act(
                    store,
                    |open, vault| open.set_category(vault, choice, category),
                    |(), _| step,
                )?;
            }
            A::SameAs {
                mention,
                scope,
                target,
            } => {
                let one = self.mention(mention)?;
                let choices = [choice(mention, scope)];
                let apart = self.dismissed.clone();
                self.same_as(store, &one, &target, |open, vault, whom| {
                    open.same_as(vault, &choices, whom, &apart)
                })?;
            }
            A::NewAlias { mention } => {
                let one = self.mention(mention)?;
                let choice = choice(mention, Scope::This);
                self.act(
                    store,
                    |open, vault| open.new_alias(vault, choice, None),
                    |number, open| by_alias(StepKind::NewAlias, &one, *number, open),
                )?;
            }
            A::SetOwner { identity, owner } => {
                let contact = number(&identity)?;
                let owner = owner.as_deref().map(number).transpose()?;
                let done = self.open.set_belongs(Some(store), contact, owner);
                self.did(done)?;
            }
            A::Link { from, into } => {
                let all: Vec<_> = (from.iter().filter(|from| **from != into))
                    .map(|from| self.first_of(from))
                    .collect::<Result<_, _>>()?;
                let choice = |one: &Mention| Choice {
                    at: one.at,
                    reach: Reach::All,
                };
                let choices: Vec<_> = all.iter().map(choice).collect();
                let one = all.first().ok_or(ReviewError::NotFound)?;
                self.same_as(store, one, &into, |open, vault, whom| {
                    open.link(vault, &choices, whom)
                })?;
            }
            A::Separate { mention } => {
                let one = self.mention(mention)?;
                let name = one.joined.ok_or(ReviewError::NotFound)?;
                let done = self.open.separate(store, name);
                self.did(done)?;
            }
            A::DismissHint { from, into } => {
                let (from, into) = (number(&from)?, number(&into)?);
                self.dismiss(store, from, into)?;
            }
            A::ProposeNames { .. } => {}
            A::Undo => self.travel(true)?,
            A::Redo => self.travel(false)?,
        }
        Ok(())
    }

    fn first_of(&mut self, identity: &str) -> Result<Mention, ReviewError> {
        let who = who_of(identity).ok_or(ReviewError::NotFound)?;
        self.open.asks();
        let mut mentions = self.open.mentions().into_iter();
        mentions
            .find(|one| one.who == who)
            .ok_or(ReviewError::NotFound)
    }

    fn same_as(
        &mut self,
        store: &Store,
        one: &Mention,
        target: &str,
        act: impl FnOnce(&mut OpenDocument, Option<&Store>, Whom) -> Result<Done<Number>, Undone>,
    ) -> Result<(), ReviewError> {
        let there = self.first_of(target);
        let subject = there.as_ref().ok().and_then(|there| there.words.clone());
        let step = |open: &OpenDocument, number: Number| {
            let subject = subject.or_else(|| open.names().alias(number));
            let subject = subject.unwrap_or_default();
            Step::new(StepKind::SameAs, subject, Some(place(one)))
        };
        let whom = match who_of(target) {
            // It may stand in another document of the Project only.
            Some(Who::Known(number)) => Whom::Name(number),
            _ => Whom::At(there?.at),
        };
        self.act(
            store,
            |open, vault| act(open, vault, whom),
            |number, open| step(open, *number),
        )
        .map(drop)
    }
}

fn number(identity: &str) -> Result<Number, ReviewError> {
    match who_of(identity) {
        Some(Who::Known(number)) => Ok(number),
        _ => Err(ReviewError::NotFound),
    }
}

fn place(one: &Mention) -> std::ops::Range<usize> {
    one.at.start..one.at.end
}

fn by_words(kind: StepKind, one: &Mention) -> Step {
    let words = one.words.clone().unwrap_or_default();
    Step::new(kind, words, Some(place(one)))
}

fn by_alias(kind: StepKind, one: &Mention, number: Number, open: &OpenDocument) -> Step {
    let alias = open.names().alias(number).unwrap_or_default();
    Step::new(kind, alias, Some(place(one)))
}

/// Why `one`, which is still asked about, can't be replaced.
fn left_in_text(one: &Mention) -> Option<ChangeInText> {
    match &one.is {
        Is::Asked(proposal) => proposal.blocked.map(|cause| ChangeInText {
            wording: proposal.words.clone(),
            cause,
        }),
        _ => None,
    }
}
