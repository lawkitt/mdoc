//! What the review screen draws, rebuilt after every transition: the text,
//! its mentions with their source byte ranges, identities by category, merge
//! hints and the undo history's ends. Swift and Kotlin keep only view state
//! beside it.
use super::{Document, StepKind, line::Step};
use crate::{
    open::{self, Is, Spot, Who},
    text::TextRange,
};
use mdoc_pii::{rules::Proposal, wordings::InTextCause};

/// `mdoc_pii::Category`, as the platforms see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Person,
    Organization,
    Email,
    Url,
    Phone,
    Address,
    Identity,
    Tax,
    Bank,
    CaseNumber,
    Date,
    Other,
}

impl From<mdoc_pii::Category> for Category {
    fn from(category: mdoc_pii::Category) -> Self {
        use mdoc_pii::Category as C;
        match category {
            C::Person => Self::Person,
            C::Organization => Self::Organization,
            C::Email => Self::Email,
            C::Url => Self::Url,
            C::Phone => Self::Phone,
            C::Address => Self::Address,
            C::Identity => Self::Identity,
            C::Tax => Self::Tax,
            C::Bank => Self::Bank,
            C::CaseNumber => Self::CaseNumber,
            C::Date => Self::Date,
            C::Other => Self::Other,
        }
    }
}

impl From<Category> for mdoc_pii::Category {
    fn from(category: Category) -> Self {
        match category {
            Category::Person => Self::Person,
            Category::Organization => Self::Organization,
            Category::Email => Self::Email,
            Category::Url => Self::Url,
            Category::Phone => Self::Phone,
            Category::Address => Self::Address,
            Category::Identity => Self::Identity,
            Category::Tax => Self::Tax,
            Category::Bank => Self::Bank,
            Category::CaseNumber => Self::CaseNumber,
            Category::Date => Self::Date,
            Category::Other => Self::Other,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MentionState {
    /// A candidate waiting for Replace or Keep.
    Proposed,
    /// Replaced: the text holds the alias.
    Replaced,
    /// Kept: the text holds the original.
    Kept,
}

/// One mention in the text, in source order.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    /// Byte range in `ReviewSnapshot::text`; transitions name mentions by it.
    pub range: TextRange,
    pub state: MentionState,
    /// The original wording; for a replaced mention, what the alias stands
    /// for, or the alias itself once its name was forgotten.
    pub original: String,
    /// The alias it has or gets; only its label for somebody new, and none for
    /// a kept mention.
    pub alias: Option<String>,
    pub category: Category,
    /// Its `IdentityRow::id`.
    pub identity: String,
    /// Its own name was combined into another, which it shows.
    pub joined: bool,
    /// The user put it under its name, which has other places too: the card
    /// starts with this one only.
    pub alone: bool,
    /// Stays the same across Replace, Keep, Undo and Redo; transitions by id
    /// take it. Typing before the mention changes it.
    pub id: u64,
}

/// Where a document's review stands, as lists and the review bar show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentPhase {
    /// No scan, nor the user, looked through all of it.
    Unscanned,
    /// Scanned, with proposals waiting.
    Reviewing,
    /// Scanned, nothing waiting: ready for Copy for AI.
    Ready,
}

impl DocumentPhase {
    pub(crate) fn of(scanned: bool, proposed: u64) -> Self {
        match (scanned, proposed) {
            (false, _) => Self::Unscanned,
            (true, 0) => Self::Ready,
            (true, _) => Self::Reviewing,
        }
    }
}

/// One name in the document, and its wordings there.
#[derive(Clone, Debug, PartialEq)]
pub struct IdentityRow {
    /// Its number in the Vault. Somebody new, and words that were kept, have
    /// a key of this document instead.
    pub id: String,
    /// Empty for words that were kept.
    pub alias: String,
    pub category: Category,
    /// As they stand in the document: the kept one of a combined name, and
    /// then the fullest first.
    pub originals: Vec<String>,
    /// Proposed and replaced mentions.
    pub mentions: u64,
    pub proposed: u64,
    /// Belongs to…: the person or organization a contact or identifier
    /// belongs to.
    pub owner: Option<String>,
    /// Proposed while any mention is; kept when every mention is kept;
    /// replaced otherwise.
    pub state: MentionState,
    /// What the identity list counts, and All reaches: every mention of it.
    pub mention_count: u64,
}

/// One row of the category menu: choosing `category` gives `alias`, or
/// keeps the alias as it is when `None` (desktop's #179).
#[derive(Clone, Debug, PartialEq)]
pub struct CategoryChoice {
    pub category: Category,
    pub alias: Option<String>,
    /// The mention's name is in this category already.
    pub current: bool,
}

/// An undo step Undo or Redo reaches: the toast names it, and
/// the bar moves to where it acted.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryStep {
    /// Another one means that the action made a step.
    pub id: u64,
    pub kind: StepKind,
    /// "Replace · Riverside Holdings", "Same as · Maya Bennett".
    pub label: String,
    /// What the label names after the kind: a wording, an alias, a
    /// category, a count; empty for none.
    pub subject: String,
    /// The mention it acted on, in this snapshot's text.
    pub range: Option<TextRange>,
    /// The identity there now.
    pub identity: Option<String>,
}

/// Two identities that look like one subject; linking them is
/// the user's explicit choice.
#[derive(Clone, Debug, PartialEq)]
pub struct LinkHint {
    pub from: String,
    pub into: String,
    /// The fuller identity's primary wording: "Looks like …".
    pub wording: String,
}

/// `wording`, a name that no alias can replace where it stands: the user
/// changes the text there.
#[derive(Clone, Debug, PartialEq)]
pub struct ChangeInText {
    pub wording: String,
    pub cause: InTextCause,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewSnapshot {
    pub title: String,
    /// An import's note as one line: the notice, then the counts. The apps
    /// show it until they show `notice` and `left_out` apart (ROADMAP
    /// Comments item 4).
    pub warning: Option<String>,
    /// An import's notice: a partial import (pages OCR skipped).
    pub notice: Option<String>,
    /// The left-out line: what else the Markdown leaves out, counted
    /// ("2 pictures not imported. 3 comments not shown.").
    pub left_out: Option<String>,
    /// The Markdown source; mention ranges index it.
    pub text: String,
    pub mentions: Vec<Mention>,
    /// In category order (Person, Organization, …), then by first mention.
    pub identities: Vec<IdentityRow>,
    /// Merge hints, without the ones dismissed here or in the Project.
    pub link_hints: Vec<LinkHint>,
    pub proposed: u64,
    /// Of `proposed`, what Replace all takes: the others are decided one by
    /// one.
    pub replaceable: u64,
    pub replaced: u64,
    pub kept: u64,
    pub project_id: Option<String>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// The step Undo reverts; after a redo, the step it made again.
    pub undo_step: Option<HistoryStep>,
    /// The step Redo makes again; after an undo, the step it undid.
    pub redo_step: Option<HistoryStep>,
    /// A scan, or the user, looked through all of it, even if nothing was
    /// found; kept with the document.
    pub scanned: bool,
    pub phase: DocumentPhase,
    /// Words that were kept, which no identity in `identities` has. In order
    /// of first mention.
    pub kept_identities: Vec<IdentityRow>,
    /// Changes when `text` does, and only then: an app keeps what it built
    /// from the text (its Markdown styling) while this stays.
    pub text_revision: u64,
    /// What the last Replace left, for the app to say why. Cleared by the
    /// next step.
    pub refused: Option<ChangeInText>,
}

pub(super) fn text_revision(text: &str) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    hasher.finish()
}

/// `Mention::id` of the mention at `at`.
pub(super) fn mention_id(at: Spot) -> u64 {
    (at.start as u64) << 32 | at.end as u64 & u64::from(u32::MAX)
}

pub(super) fn spot_of(mention: u64) -> Spot {
    Spot {
        start: (mention >> 32) as usize,
        end: (mention & u64::from(u32::MAX)) as usize,
    }
}

/// `IdentityRow::id` of `who`.
pub(super) fn identity_id(who: &Who) -> String {
    match who {
        Who::Known(number) => number.to_string(),
        Who::New(key) => format!("new:{key}"),
        Who::Words(words) => format!("kept:{words}"),
    }
}

pub(super) fn who_of(identity: &str) -> Option<Who> {
    if let Some(key) = identity.strip_prefix("new:") {
        return Some(Who::New(key.to_owned()));
    }
    match identity.strip_prefix("kept:") {
        Some(words) => Some(Who::Words(words.to_owned())),
        None => identity.parse().ok().map(Who::Known),
    }
}

fn mention(one: &open::Mention) -> Mention {
    let kept = one.is == Is::Kept;
    Mention {
        range: TextRange::of(&one.range),
        state: match one.is {
            Is::Asked(_) => MentionState::Proposed,
            Is::Placed { .. } => MentionState::Replaced,
            Is::Kept => MentionState::Kept,
        },
        original: one.words.clone().unwrap_or_else(|| one.alias.clone()),
        alias: (!kept).then(|| one.alias.clone()),
        category: one.category.into(),
        identity: identity_id(&one.who),
        joined: one.joined.is_some(),
        alone: one.alone,
        id: mention_id(one.at),
    }
}

fn row(row: open::Row) -> IdentityRow {
    let active = row.asked + row.placed;
    IdentityRow {
        id: identity_id(&row.who),
        alias: row.alias,
        category: row.category.into(),
        originals: row.words,
        mentions: active as u64,
        proposed: row.asked as u64,
        owner: row.belongs.map(|number| identity_id(&Who::Known(number))),
        state: match (row.asked, active) {
            (0, 0) => MentionState::Kept,
            (0, _) => MentionState::Replaced,
            _ => MentionState::Proposed,
        },
        mention_count: (active + row.kept) as u64,
    }
}

impl Document {
    pub(super) fn snapshot(&mut self) -> ReviewSnapshot {
        let asks = self.open.asks().to_vec();
        let replaceable = Proposal::for_all(asks).len() as u64;
        let shown = self.open.mentions();
        let rows = self.open.rows(&shown);
        let may_be = self.open.may_be(&rows, &self.dismissed, &[]);
        let known = |who: &Who| matches!(who, Who::Known(_)).then(|| identity_id(who));
        let mut link_hints = Vec::new();
        for one in &may_be {
            for whom in &one.fits {
                // The phones merge what stands here.
                let into = rows.iter().find(|row| row.who == *whom);
                if let (Some(from), Some(id), Some(into)) = (known(&one.name), known(whom), into) {
                    let wording = into.words.first().cloned().unwrap_or_default();
                    link_hints.push(LinkHint {
                        from,
                        into: id,
                        wording,
                    });
                }
            }
        }
        let mentions: Vec<Mention> = shown.iter().map(mention).collect();
        let count = |state| mentions.iter().filter(|one| one.state == state).count() as u64;
        let step = |step: &Step| {
            let here = step.at.as_ref().and_then(|at| {
                (shown.iter()).find(|one| one.at.start < at.end && at.start < one.at.end)
            });
            HistoryStep {
                id: step.id,
                kind: step.kind,
                label: step.label(),
                subject: step.subject.clone(),
                range: (step.at.as_ref()).map(|at| TextRange::of(&self.open.shown(at))),
                identity: here.map(|one| identity_id(&one.who)),
            }
        };
        let (kept_identities, identities) = (rows.into_iter().map(row))
            .partition(|row: &IdentityRow| row.state == MentionState::Kept);
        let text = self.open.text().to_owned();
        let (scanned, proposed) = (self.open.is_looked_through(), count(MentionState::Proposed));
        ReviewSnapshot {
            can_undo: self.line.undo_step().is_some(),
            can_redo: self.line.redo_step().is_some(),
            undo_step: self.line.undo_step().map(step),
            redo_step: self.line.redo_step().map(step),
            title: self.title.clone(),
            warning: self.note.warning.clone(),
            notice: self.note.notice.clone(),
            left_out: self.note.left_out.clone(),
            text_revision: text_revision(&text),
            text,
            link_hints,
            proposed,
            replaceable,
            replaced: count(MentionState::Replaced),
            kept: count(MentionState::Kept),
            identities,
            kept_identities,
            mentions,
            project_id: self.project().map(str::to_owned),
            scanned,
            phase: DocumentPhase::of(scanned, proposed),
            refused: self.refused.clone(),
        }
    }
}
