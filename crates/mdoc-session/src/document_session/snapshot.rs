//! What the review screen draws, rebuilt after every transition: the text,
//! its mentions with their source byte ranges, identities by category, merge
//! hints and the undo history's ends. Swift and Kotlin keep only view state
//! beside it.
use super::review::{Focus, ReviewText, Step, StepKind};
use crate::{
    review::{asked_name, only_asked_of},
    text::TextRange,
};
use std::collections::HashMap;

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

/// A mention that may be a known person or someone else ("Bennett" in
/// "Daniel Bennett" beside Maya Bennett): the question the user answers
/// (`ReviewAction::AnswerDoubt`). Until then no action on all of the known
/// person's mentions decides it.
#[derive(Clone, Debug, PartialEq)]
pub struct Doubt {
    /// The other full name it stands in: "Daniel Bennett".
    pub name: String,
    /// The known person's name: "Maya Bennett".
    pub known: String,
    /// Whether Same person gives the whole name the known one's alias. With
    /// no one left to join, it gets an alias of its own, as Different
    /// person does.
    pub joins: bool,
}

/// One mention in the text, in source order.
#[derive(Clone, Debug, PartialEq)]
pub struct Mention {
    /// Byte range in `ReviewSnapshot::text`; transitions name mentions by it.
    pub range: TextRange,
    pub state: MentionState,
    /// The original wording; for a replaced mention, what the alias stands for.
    pub original: String,
    /// The alias it has or would get; none for a kept mention without an identity.
    pub alias: Option<String>,
    pub category: Category,
    /// Its identity's `IdentityRow::id`.
    pub identity: Option<String>,
    /// Stays the same while the mention does, across Replace, Keep, edits
    /// elsewhere, Undo and Redo; transitions by id take it.
    pub id: u64,
    /// Its question, while it is proposed and in doubt.
    pub doubt: Option<Doubt>,
}

/// Where a document's review stands, as lists and the review bar show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DocumentPhase {
    /// Never scanned, nor proposed names some other way.
    Unscanned,
    /// Scanned, with proposals waiting. In a list with none proposed: moved
    /// since its last save, so not Ready until its next save, which Copy for
    /// AI and Share make (#1292); "Moved · open it to share".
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

/// One identity: an alias and the wordings it stands for.
#[derive(Clone, Debug, PartialEq)]
pub struct IdentityRow {
    /// Its name's id. An identity whose name could not be written has a key
    /// of this session instead, which the Vault takes for no name.
    pub id: String,
    pub alias: String,
    pub category: Category,
    /// The primary wording first, the one restore puts back.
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
    /// What the identity list counts, and All reaches: every mention of it
    /// in the text (kept ones included) but those in doubt.
    pub mention_count: u64,
    /// Its proposed mentions in doubt (`Mention::doubt`).
    pub doubts: u64,
    /// Whether another name may be joined to it: not while only questions
    /// are left of it. Same as and a merge into it are refused then.
    pub joinable: bool,
}

/// One row of the category menu: choosing `category` gives `alias`, or
/// keeps the alias as it is when `None` (desktop's #179).
#[derive(Clone, Debug, PartialEq)]
pub struct CategoryChoice {
    pub category: Category,
    pub alias: Option<String>,
    /// The mention's identity is in this category already.
    pub current: bool,
}

/// An undo step Undo or Redo reaches: the toast names it, and
/// the bar moves to where it acted.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryStep {
    pub kind: StepKind,
    /// "Replace · Riverside Holdings", "Same as · Maya Bennett".
    pub label: String,
    /// What the label names after the kind: a wording, an alias, a
    /// category, a count; empty for none.
    pub subject: String,
    /// The mention it acted on, in this snapshot's text: for the step Undo
    /// reverts, where it is now; for the one Redo makes, where it is before.
    pub range: Option<TextRange>,
    /// The identity it acted on, in this snapshot.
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
    pub replaced: u64,
    pub kept: u64,
    pub project_id: Option<String>,
    pub can_undo: bool,
    pub can_redo: bool,
    /// The step Undo reverts; after a redo, the step it made again.
    pub undo_step: Option<HistoryStep>,
    /// The step Redo makes again; after an undo, the step it undid.
    pub redo_step: Option<HistoryStep>,
    /// Scanned, or names proposed some other way, even if none were found;
    /// kept with the document.
    pub scanned: bool,
    /// An edit changed paragraphs not scanned since: the document is not
    /// Ready, even with nothing proposed, until `DocumentSession::scan_edits`.
    pub edits_unscanned: bool,
    pub phase: DocumentPhase,
    /// Names kept everywhere: no identity in `identities` any more, but
    /// their kept mentions still name them, so the list shows them as kept.
    /// In order of first mention.
    pub kept_identities: Vec<IdentityRow>,
    /// Changes when `text` does, and only then: an app keeps what it built
    /// from the text (its Markdown styling) while this stays.
    pub text_revision: u64,
    /// What the last step refused, for the app to say: words Replace left,
    /// because an alias there would run on into the text after them; or an
    /// Undo or Redo of a name another document changed since, where the
    /// text shows the names as they are now (#1645). Cleared by the next
    /// step.
    pub refused: Option<String>,
}

/// The snapshot of `document`, whose ids are synced (`ReviewText::sync_ids`).
pub(super) fn of(
    title: &str,
    note: &super::intake::ImportNote,
    document: &ReviewText,
    project_id: Option<&str>,
    scanned: bool,
) -> ReviewSnapshot {
    let id = |range: &std::ops::Range<usize>| {
        let id = document.ids.id(range);
        debug_assert!(id.is_some(), "mention ids are synced");
        id.unwrap_or_default()
    };
    let review = &document.review;
    let ids = document.name_ids();
    let alias = |identity: Option<u64>| {
        identity
            .and_then(|id| review.identity(id))
            .map(|i| i.alias.clone())
    };
    let asked = review.uncertain_mentions();
    let only_asked = only_asked_of(&asked, review, &document.text);
    let doubts: HashMap<_, _> = (asked.into_iter())
        .map(|m| {
            let doubt = Doubt {
                joins: !only_asked.contains(&m.identity),
                name: document.text.get(m.name).unwrap_or_default().to_owned(),
                known: asked_name(review, m.identity),
            };
            ((m.range.start, m.range.end), doubt)
        })
        .collect();
    let mut mentions = Vec::new();
    for candidate in review.candidates() {
        let Some(variant) = review.variant(candidate.variant) else {
            continue;
        };
        let identity = review.occurrence_identity(candidate.variant, &candidate.range);
        mentions.push(Mention {
            range: TextRange::of(&candidate.range),
            state: MentionState::Proposed,
            original: variant.original.to_string(),
            alias: alias(identity),
            category: identity
                .and_then(|id| review.identity(id))
                .map_or(variant.category, |i| i.category)
                .into(),
            identity: identity.map(|id| ids.id(id)),
            id: id(&candidate.range),
            doubt: (doubts.get(&(candidate.range.start, candidate.range.end))).cloned(),
        });
    }
    for applied in review.applied() {
        mentions.push(Mention {
            range: TextRange::of(&applied.range),
            state: MentionState::Replaced,
            original: review.applied_wording(applied).to_string(),
            alias: Some(applied.step.after.to_string()),
            category: applied.step.category.into(),
            identity: Some(applied.step.identity)
                .filter(|id| *id != 0)
                .map(|id| ids.id(id)),
            id: id(&applied.range),
            doubt: None,
        });
    }
    let kept = review.kept_mentions();
    for (range, original, identity) in &kept {
        mentions.push(Mention {
            range: TextRange::of(range),
            state: MentionState::Kept,
            original: original.to_string(),
            alias: alias(*identity),
            category: (review.kept_category(range))
                .unwrap_or(mdoc_pii::Category::Other)
                .into(),
            identity: identity.map(|id| ids.id(id)),
            id: id(range),
            doubt: None,
        });
    }
    mentions.sort_by_key(|m| (m.range.start, m.range.end));
    // Each identity's mentions: how many, and in which states.
    #[derive(Default)]
    struct Tally {
        count: u64,
        proposed: u64,
        kept: u64,
        doubts: u64,
    }
    let mut tallies: HashMap<&str, Tally> = HashMap::new();
    for m in &mentions {
        if let Some(identity) = m.identity.as_deref() {
            let tally = tallies.entry(identity).or_default();
            tally.count += 1;
            tally.proposed += u64::from(m.state == MentionState::Proposed);
            tally.kept += u64::from(m.state == MentionState::Kept);
            tally.doubts += u64::from(m.doubt.is_some());
        }
    }
    let state = |tally: Option<&Tally>| match tally {
        Some(t) if t.proposed > 0 => MentionState::Proposed,
        Some(t) if t.kept == t.count => MentionState::Kept,
        _ => MentionState::Replaced,
    };

    // A row's first wording is what restore puts back for its alias; its
    // other wordings are this document's own, not kept, longest first.
    let door = review.names();
    let names = door.names();
    let forgotten = |key: &str| (names.iter()).any(|name| name.id == key && name.forgotten);
    let restore = mdoc_pii::restore::RestoreMap::from_names(names.clone());
    // What restore puts back for a name's own alias: its group's primary
    // wording, read under the name itself, never another name the alias
    // also reads as.
    let restored = |key: &str, alias: &str| {
        let index = (restore.names().iter()).position(|identity| identity.id == key)?;
        let restored = restore.restore_read(alias, &[(0..alias.len(), Some(index))]);
        (restored.restored.len() == 1).then_some(restored.text)
    };
    let first: HashMap<&str, u64> = mentions.iter().rev().fold(HashMap::new(), |mut first, m| {
        if let Some(id) = m.identity.as_deref() {
            first.insert(id, m.range.start);
        }
        first
    });
    let mut identities: Vec<_> = review
        .active_identities()
        .into_iter()
        .filter_map(|id| {
            let identity = review.identity(id)?;
            let row = ids.id(id);
            // A name its table forgot has no row (Decision 16).
            if !identity.key.is_empty() && forgotten(&identity.key) {
                return None;
            }
            let mut originals: Vec<String> = restored(&identity.key, &identity.alias)
                .into_iter()
                .collect();
            let mut own: Vec<&str> = (mentions.iter())
                .filter(|m| m.identity.as_ref() == Some(&row) && m.state != MentionState::Kept)
                .map(|m| m.original.as_str())
                .collect();
            own.sort_by_key(|wording| std::cmp::Reverse(wording.chars().count()));
            for wording in own {
                if !originals.iter().any(|o| o == wording) {
                    originals.push(wording.to_owned());
                }
            }
            if originals.is_empty() {
                originals.extend(review.identity_wording(id).map(|w| w.to_string()));
            }
            let tally = tallies.get(row.as_str());
            // `Review::identity_count`, from the mentions already found: it
            // walks every mention for each identity.
            let mentions = tally.map_or(0, |t| t.count - t.kept);
            Some(IdentityRow {
                id: row,
                alias: identity.alias.clone(),
                category: identity.category.into(),
                originals,
                mentions,
                proposed: tally.map_or(0, |t| t.proposed),
                owner: identity.owner.map(|id| ids.id(id)),
                state: state(tally),
                mention_count: tally.map_or(0, |t| t.count - t.doubts),
                doubts: tally.map_or(0, |t| t.doubts),
                joinable: !only_asked.contains(&id),
            })
        })
        .collect();
    let order = |category: Category| {
        mdoc_pii::Category::ALL
            .iter()
            .position(|c| Category::from(*c) == category)
            .unwrap_or(usize::MAX)
    };
    identities.sort_by_key(|row| {
        (
            order(row.category),
            first.get(row.id.as_str()).copied().unwrap_or(u64::MAX),
        )
    });
    // Names kept everywhere, which no active identity lists.
    let listed: std::collections::HashSet<&str> =
        identities.iter().map(|row| row.id.as_str()).collect();
    let mut kept_identities: Vec<IdentityRow> = Vec::new();
    for m in &mentions {
        let Some(id) = (m.identity.as_ref()).filter(|id| !listed.contains(id.as_str())) else {
            continue;
        };
        if m.state != MentionState::Kept || m.alias.is_none() {
            continue;
        }
        // The same rules as an active row: no row for a forgotten name,
        // and what restore puts back first, then the kept wordings.
        let key = (ids.identity(id))
            .and_then(|id| review.identity(id))
            .map(|identity| identity.key.as_str());
        if key.is_some_and(|key| !key.is_empty() && forgotten(key)) {
            continue;
        }
        match kept_identities.iter_mut().find(|row| row.id == *id) {
            Some(row) => {
                if !row.originals.contains(&m.original) {
                    row.originals.push(m.original.clone());
                }
                row.mentions += 1;
                row.mention_count += 1;
            }
            None => kept_identities.push(IdentityRow {
                id: id.clone(),
                alias: m.alias.clone().unwrap_or_default(),
                category: m.category,
                originals: {
                    let alias = m.alias.as_deref().unwrap_or_default();
                    let mut originals: Vec<String> = key
                        .and_then(|key| restored(key, alias))
                        .into_iter()
                        .collect();
                    if !originals.contains(&m.original) {
                        originals.push(m.original.clone());
                    }
                    originals
                },
                mentions: 1,
                proposed: 0,
                owner: None,
                state: MentionState::Kept,
                mention_count: 1,
                doubts: 0,
                joinable: true,
            }),
        }
    }
    let counts = document.counts();
    let proposed = counts.proposed;
    let step = |(step, focus): (&Step, &Focus)| {
        let mention = focus
            .range
            .as_ref()
            .and_then(|r| mentions.iter().find(|m| m.range == TextRange::of(r)));
        HistoryStep {
            kind: step.kind,
            label: step.label(),
            subject: step.subject.clone(),
            range: focus.range.as_ref().map(TextRange::of),
            identity: (mention.and_then(|m| m.identity.clone()))
                .or_else(|| focus.identity.map(|id| ids.id(id))),
        }
    };
    let undo_step = document.undo_step().map(step);
    let redo_step = document.redo_step().map(step);
    ReviewSnapshot {
        can_undo: document.can_undo(),
        can_redo: document.can_redo(),
        undo_step,
        redo_step,
        title: title.to_owned(),
        warning: note.warning.clone(),
        notice: note.notice.clone(),
        left_out: note.left_out.clone(),
        text: document.text.clone(),
        link_hints: document
            .merge_hints()
            .into_iter()
            .filter(|hint| !only_asked.contains(&hint.from) && !only_asked.contains(&hint.into))
            .map(|hint| LinkHint {
                from: ids.id(hint.from),
                into: ids.id(hint.into),
                wording: hint.wording.to_string(),
            })
            .collect(),
        proposed,
        replaced: counts.replaced,
        kept: counts.kept,
        identities,
        mentions,
        project_id: project_id.map(str::to_owned),
        scanned,
        edits_unscanned: review.edits_unscanned(),
        phase: DocumentPhase::of(scanned, proposed),
        kept_identities,
        text_revision: document.text_revision,
        refused: document.refused.clone(),
    }
}

/// `snapshot` as Fix the words shows it for the mention at `range`
/// (`review::Draft`): a replaced mention's original in place of its alias,
/// as a proposal, and the mentions after it moved along.
pub(super) fn draft(
    mut snapshot: ReviewSnapshot,
    range: &std::ops::Range<usize>,
    draft: &super::review::words::Draft,
) -> ReviewSnapshot {
    let Some(alias) = draft.replaced.as_ref() else {
        return snapshot;
    };
    let shift = draft.wording.len() as i64 - alias.len() as i64;
    let at = TextRange::of(range);
    for mention in &mut snapshot.mentions {
        if mention.range == at {
            mention.range = TextRange::of(&draft.wording);
            mention.state = MentionState::Proposed;
        } else if mention.range.start >= at.end {
            mention.range.start = mention.range.start.saturating_add_signed(shift);
            mention.range.end = mention.range.end.saturating_add_signed(shift);
        }
    }
    snapshot.text = draft.text.clone();
    snapshot.text_revision = super::review::text_revision(&draft.text);
    snapshot
}
