//! Readiness checked when text leaves (#1091 Decision 19). Ready stays
//! "scanned, and no proposals left", decided by the caller at each save
//! and kept as the fingerprint of the text last saved while Ready: on a
//! phone below the name finder's floor, "names decided by hand, none left"
//! (#1091 Q4), with `scanned` left false and the user's "I checked the
//! names myself" kept beside it (item 48); the AI text is computed from the Document's
//! Markdown on every outbound read and checked against the names its
//! Project knows then. The Vault stores no AI text, so a name another
//! Document adds to the Project makes this one not Ready without touching
//! its file.
use super::Vault;
use crate::{
    VaultError,
    names::{self, NamesTable, Owner},
    records::{Document, ReplyOwner},
};
use mdoc_pii::{names::NameView, restore::RestoreMap};
use sha2::Digest;
use std::ops::Range;

/// Whether a Document may leave for an AI now: Copy for AI, Share, the
/// shelf, the AI connector.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Readiness {
    Ready,
    /// Never saved while Ready: not scanned (nor decided by hand below the
    /// floor and checked by the user), or proposals were left.
    NotReviewed,
    /// Its text is not the text it saved while Ready.
    ChangedSinceReview,
    /// Its text still holds this many names its Project knows (its own
    /// mapping while Unfiled) by an original wording: a name another
    /// Document added since, a Keep, or an edit.
    NamesNotReplaced(usize),
}

impl Readiness {
    pub fn is_ready(self) -> bool {
        self == Self::Ready
    }
}

/// What [`Vault::text_for_ai_in`] read of a Document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiRead {
    /// Its text for AI when Ready now, else why not.
    pub checked: Result<AiText, Readiness>,
    /// Its Markdown's length in characters, and its words.
    pub chars: usize,
    pub words: usize,
    /// The revisions of the Document, its Project's record and its
    /// Project's table read.
    pub at: ReadAt,
}

/// The revisions a read of a Document checked: its own, its Project's and
/// its Project's table's. A write to any since then (an edit, a move, an
/// exclusion, a name) bumps one of them: a name made in the Project
/// between the check and the release bumps only the table's
/// (docs/specs/names-commit.md, One moment).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadAt {
    pub document: u64,
    pub project: u64,
    pub names: u64,
}

/// A Ready Document's text for AI, the note apart:
/// [`Vault::text_for_ai`] is `note` then `markdown`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AiText {
    /// The note naming its first aliases; empty when it names none.
    pub note: String,
    pub markdown: String,
}

/// The fingerprint of a text saved while Ready: SHA-256, hex.
fn fingerprint(text: &str) -> String {
    sha2::Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

impl Document {
    /// Before a save: whether its Markdown is Ready as the review counts it
    /// (scanned, and no proposals left; below the floor, no proposals left
    /// of names decided by hand). Keeps the fingerprint of the text as it
    /// is now, or forgets it. The fingerprint alone decides: `scanned` is
    /// not asked again.
    pub fn set_ready(&mut self, ready: bool) {
        self.ready_fingerprint = ready.then(|| fingerprint(&self.markdown));
    }

    /// Its readiness against `known`, the names its owner's table holds
    /// now as it reads them. Saved Ready unscanned, it counts only once the
    /// user checked its names (item 48): one saved by hand below the floor
    /// before that check existed is not Ready.
    fn readiness(&self, known: &Known) -> Readiness {
        let Some(saved) = self.ready_fingerprint.as_deref() else {
            return Readiness::NotReviewed;
        };
        if !self.scanned && !self.names_checked_by_hand {
            return Readiness::NotReviewed;
        }
        // A saved review that does not open over its text and table says
        // nothing of how its names show now.
        let Some(render) = &known.render else {
            return Readiness::NotReviewed;
        };
        // The text as it leaves, each name as it shows now (Decision 54).
        // A name standing wholly inside one of its Not a name and Keep
        // occurrences is excused: the document's own marks (Decision 49),
        // by place, never by spelling. One reaching past them still counts.
        // A Keep another document's replacement revoked counts where it
        // stands, whatever its text reads now.
        let (sent, exempt) = rendered(&self.markdown, render, &known.exempt);
        let mut missed =
            RestoreMap::from_names(known.counted()).known_aliases_outside(&sent, &exempt);
        missed.extend(known.revoked.iter().cloned());
        match missed.len() {
            0 if saved == fingerprint(&self.markdown) => Readiness::Ready,
            0 => Readiness::ChangedSinceReview,
            missed => Readiness::NamesNotReplaced(missed),
        }
    }
}

/// The names a document is checked against, read with it under one lock.
pub(super) struct Known {
    /// The wordings it marked Not a name, which the table keeps for
    /// another document's sake.
    not_names: Vec<String>,
    /// Every name of the table as its door reads it, each with the name it
    /// shows as: what a text it sends may not hold written out, and the
    /// aliases a reopened document relinks.
    names: Vec<(NameView, String)>,
    /// The revision of the table read.
    revision: u64,
    /// The edits that make each replaced occurrence the alias its name
    /// shows as in that table (Decision 54), in source order; `None` when
    /// its saved review does not open there.
    render: Option<Vec<(Range<usize>, String)>>,
    /// Its Not a name and Keep occurrences in its stored text, a Keep's
    /// with the alias its name shows as: what each excuses. A Keep that
    /// excuses nothing has an empty alias.
    exempt: Vec<(Range<usize>, Option<String>)>,
    /// The aliases of the names its Keeps keep that another document of
    /// its owner hides or a reply of its own names now: each counts as
    /// written out, by its Keep's place, not found again by spelling.
    revoked: Vec<String>,
    /// Its `left_off` wordings not counted now, by group and spelling: no
    /// other document of its owner refers to a name of that group and no
    /// reply of its own names one (Decision 55).
    left_off: Vec<(String, String)>,
}

impl Known {
    /// Every name a text it sends may not hold written out, without the
    /// wordings it may leave off now, each in its own group only.
    fn counted(&self) -> Vec<NameView> {
        (self.names.iter())
            .map(|(name, shown)| {
                let mut name = name.clone();
                let left = |o: &str| (self.left_off.iter()).any(|(g, w)| g == shown && w == o);
                name.wordings.retain(|(_, wording)| !left(wording));
                name
            })
            .collect()
    }

    /// [`Self::counted`] without the wordings it marked Not a name either:
    /// what a selection copied by hand is checked against.
    fn known(&self) -> Vec<NameView> {
        let mut names = self.counted();
        for name in &mut names {
            (name.wordings).retain(|(_, w)| !self.not_names.iter().any(|n| n == w.as_ref()));
        }
        names
    }

    /// Every name of the table as its door reads it.
    fn views(&self) -> Vec<NameView> {
        self.names.iter().map(|(name, _)| name.clone()).collect()
    }
}

/// `text` with `edits` made (in source order, apart) and `ranges`, none
/// crossing an edit, moved with it.
fn rendered<T: Clone>(
    text: &str,
    edits: &[(Range<usize>, String)],
    ranges: &[(Range<usize>, T)],
) -> (String, Vec<(Range<usize>, T)>) {
    let mut out = String::with_capacity(text.len());
    let mut from = 0;
    for (range, alias) in edits {
        out.push_str(&text[from..range.start]);
        out.push_str(alias);
        from = range.end;
    }
    out.push_str(&text[from..]);
    let moved = |at: usize| moved(edits, at);
    let ranges = (ranges.iter())
        .filter(|(range, _)| {
            !edits
                .iter()
                .any(|(edit, _)| edit.start < range.end && range.start < edit.end)
        })
        .map(|(range, what)| (moved(range.start)..moved(range.end), what.clone()))
        .collect();
    (out, ranges)
}

/// Where offset `at` of a stored text lands once `edits` are made.
fn moved(edits: &[(Range<usize>, String)], at: usize) -> usize {
    (edits.iter())
        .filter(|(range, _)| range.end <= at)
        .fold(at as isize, |at, (range, alias)| {
            at + alias.len() as isize - range.len() as isize
        }) as usize
}

/// Each replaced occurrence of `document` in its text as
/// [`checked_for_ai`] renders it, with the name whose alias it shows: its
/// group's shown name, the holder of that alias in `table` (#1776). None
/// while its review does not open over the table.
pub(super) fn shown_occurrences(
    document: &Document,
    known: &Known,
    table: &NamesTable,
) -> Vec<(Range<usize>, mdoc_pii::names::NameId)> {
    let (Some(review), Some(render)) = (&document.review, &known.render) else {
        return Vec::new();
    };
    (review.applied.iter())
        .filter_map(|applied| {
            let shown = table.shown_id(&applied.name.name)?;
            let start = moved(render, applied.range.start);
            let end = match render.iter().find(|(range, _)| *range == applied.range) {
                Some((_, alias)) => start + alias.len(),
                None => moved(render, applied.range.end),
            };
            Some((start..end, shown.to_string()))
        })
        .collect()
}

impl Known {
    /// `table` as `document` reads it: without the wordings it marked Not
    /// a name (`not_names`), which the table keeps for another document's
    /// sake, as it reopens without them.
    fn of(table: &NamesTable, not_names: &[String]) -> Self {
        let names = (table.views().into_iter())
            .map(|name| {
                let shown = table.shown_id(&name.id).unwrap_or(&name.id).to_string();
                (name, shown)
            })
            .collect();
        Self {
            not_names: not_names.to_vec(),
            names,
            revision: table.revision,
            render: Some(Vec::new()),
            exempt: Vec::new(),
            revoked: Vec::new(),
            left_off: Vec::new(),
        }
    }
}

impl Vault {
    /// The names [`Self::readiness`] checks the Document `id` against: its
    /// Project's table's, or its own while Unfiled, without the wordings
    /// it took off as Not a name. A selection copied by hand is checked
    /// against them (`mdoc_pii::selection`); excluded from AI does not stop
    /// that. The Document and the names are read under the write lock, so
    /// they are one moment's (#1198).
    pub fn known_identities(&self, id: &str) -> Result<Vec<NameView>, VaultError> {
        let _lock = self.held_lock()?;
        let document = self.document(id)?;
        let known = self.known_of(&document)?;
        Ok(known.known())
    }

    /// Whether the Document `id`, as stored, may leave for an AI now:
    /// checked against the names its Project's table, or its own while
    /// Unfiled, holds now, read under one lock with it. Writes nothing. A Project that does not open
    /// fails the check with its error.
    pub fn readiness(&self, id: &str) -> Result<Readiness, VaultError> {
        let _lock = self.access.lock_unless_held()?;
        let document = self.document(id)?;
        Ok(document.readiness(&self.known_of(&document)?))
    }

    /// What Copy for AI, Share, the shelf and MCP send for the Document
    /// `id`: its Markdown after the note naming its first aliases
    /// (`mdoc_pii::handoff`), computed now and never stored. Refused with
    /// [`VaultError::ExcludedFromAi`], or [`VaultError::NotReady`] unless
    /// [`Self::readiness`] finds it Ready. The Document and the names it is
    /// checked against are read under the write lock, so they are one
    /// moment's: no write lands between the two reads (#1198). The lock is
    /// held for the two reads only, not for the check.
    pub fn text_for_ai(&self, id: &str) -> Result<String, VaultError> {
        let (document, known) = {
            let _lock = self.held_lock()?;
            let document = self.document(id)?;
            #[cfg(test)]
            tests::between_reads();
            self.checkable(document)?
        };
        match checked_for_ai(document, &known) {
            Ok(checked) => Ok(checked.note + &checked.markdown),
            Err(not) => Err(VaultError::NotReady(not)),
        }
    }

    /// The AI connector's read (ADR 0126): [`Self::text_for_ai`] of a
    /// Document of `project` only, with the note and the text apart. A
    /// Document elsewhere, in another Project or Unfiled, is
    /// [`VaultError::NotFound`] before anything of it is told; one excluded
    /// from AI is [`VaultError::ExcludedFromAi`]. The Document and the
    /// names it is checked against are read under the write lock, so they
    /// are one moment's (#1198); the check runs once it is released. Its
    /// counts come from the record checked.
    pub fn text_for_ai_in(&self, project: &str, id: &str) -> Result<AiRead, VaultError> {
        let (document, known, at) = {
            let _lock = self.write_lock()?;
            let document = self.document(id)?;
            if document.project.as_deref() != Some(project) {
                return Err(VaultError::NotFound {
                    kind: crate::ObjectKind::Document,
                    id: id.to_owned(),
                });
            }
            #[cfg(test)]
            connector_read::between_reads();
            if document.exclude_from_ai {
                return Err(VaultError::ExcludedFromAi);
            }
            let (document, known) = self.checkable(document)?;
            let project = self.project(project)?;
            let at = ReadAt {
                document: document.revision,
                project: project.revision,
                names: known.revision,
            };
            (document, known, at)
        };
        let stored = (
            document.markdown.chars().count(),
            document.markdown.split_whitespace().count(),
        );
        let checked = checked_for_ai(document, &known);
        // Sized as it leaves when it may (Decision 54).
        let (chars, words) = match &checked {
            Ok(text) => (
                text.markdown.chars().count(),
                text.markdown.split_whitespace().count(),
            ),
            Err(_) => stored,
        };
        Ok(AiRead {
            checked,
            chars,
            words,
            at,
        })
    }

    /// The revision of Project `project`'s table as stored; `.lock` held.
    pub(super) fn names_revision(&self, project: &str) -> Result<u64, VaultError> {
        let owner = crate::names::Owner::Project(project.to_owned());
        Ok(crate::names::read_table(&self.access, &owner)?.revision)
    }

    /// `document` and the names its owner's table holds now, unless it is
    /// excluded from AI; `.lock` held.
    pub(super) fn checkable(&self, document: Document) -> Result<(Document, Known), VaultError> {
        if document.exclude_from_ai {
            return Err(VaultError::ExcludedFromAi);
        }
        let known = self.known_of(&document)?;
        Ok((document, known))
    }

    /// The name Document `id` leaves under with [`Self::text_for_ai`]'s
    /// text (a shared file's name, a share sheet's subject and preview
    /// title): "Document 3 – 2026-11-25", nothing of its stored title,
    /// which may hold a name nobody reviewed (#1205). The number is its
    /// place among the Vault's Documents by creation, oldest first, so a
    /// rename, edit or move keeps it and only deleting an older Document
    /// changes it. Creation is stored in whole seconds, so Documents made in
    /// one second sort by id: a newer one may take an older one's number
    /// within that second, never after. The date is the day it was
    /// created, in UTC. Whether the
    /// Document may leave is `text_for_ai`'s to decide.
    pub fn share_name(&self, id: &str) -> Result<String, VaultError> {
        let document = self.document(id)?;
        let key = (document.created, document.id.as_str());
        let older = (self.documents().iter())
            .filter(|other| (other.created, other.id.as_str()) < key)
            .count();
        Ok(format!(
            "Document {} – {}",
            older + 1,
            utc_date(document.created)
        ))
    }

    /// The names `document` is checked against: its Project's table as
    /// stored now, or its own while Unfiled; `.lock` held.
    fn known_of(&self, document: &Document) -> Result<Known, VaultError> {
        let owner = match &document.project {
            // A Project that does not open fails the check.
            Some(project) => Owner::Project(self.project(project)?.id),
            None => Owner::Document(document.id.clone()),
        };
        let table = names::read_table(&self.access, &owner)?;
        // Its Not a name wordings, as its review saved them: a selection
        // copied by hand is checked without them.
        let not_names: Vec<String> = (document.review.iter())
            .flat_map(|review| &review.exclusions)
            .filter(|exclusion| exclusion.silent)
            .filter_map(|exclusion| document.markdown.get(exclusion.range.clone()))
            .map(str::to_string)
            .collect();
        let mut known = Known::of(&table, &not_names);
        if let Some(review) = &document.review {
            // Its Keep and left_off wordings are excused while no other
            // document of the owner hides their group and no reply of its
            // own names one (Decision 55); its Not a name ones always.
            let group = |name: &str| table.shown_id(name).map(str::to_string);
            let left_off: Vec<(String, String)> = (review.left_off.iter())
                .filter_map(|r| {
                    let wording = table.name(&r.name)?.wordings.get(r.wording as usize)?;
                    Some((group(&r.name)?, wording.as_deref()?.to_string()))
                })
                .collect();
            let keeps: Vec<(String, Range<usize>)> = (review.exclusions.iter())
                .filter(|exclusion| !exclusion.silent)
                .filter_map(|e| Some((group(e.name.as_deref()?)?, e.range.clone())))
                .collect();
            let hidden = if left_off.is_empty() && keeps.is_empty() {
                None
            } else {
                self.hidden_elsewhere(document, &owner, &table)?
            };
            let excused = |group: &String| hidden.as_ref().is_some_and(|h| !h.contains(group));
            known.left_off = left_off.into_iter().filter(|(g, _)| excused(g)).collect();
            // A Keep excuses only its own name, by the alias its group
            // shows as; a Not a name mention any name inside it.
            let alias = |group: &str| {
                (known.names.iter())
                    .find(|(name, _)| name.id == group)
                    .map(|(name, _)| name.alias.clone())
            };
            let (kept, revoked): (Vec<_>, Vec<_>) =
                keeps.into_iter().partition(|(g, _)| excused(g));
            known.revoked = (revoked.iter()).filter_map(|(g, _)| alias(g)).collect();
            // A Keep that excuses no name (of no name here, revoked) still
            // parts nothing beside it: an empty alias excuses none.
            let kept: Vec<_> = (kept.into_iter())
                .filter_map(|(g, r)| Some((r, Some(alias(&g)?))))
                .collect();
            let exempt: Vec<_> = (review.exclusions.iter())
                .filter_map(|exclusion| {
                    let range = exclusion.range.clone();
                    match exclusion.silent {
                        true => Some((range, None)),
                        false => (!kept.iter().any(|(r, _)| *r == range))
                            .then(|| (range, Some(String::new()))),
                    }
                })
                .collect();
            let exempt = exempt.into_iter().chain(kept).collect();
            known.exempt = exempt;
            // How its names show in the table now (Decision 54).
            let door = names::MemoryNames::of(table);
            known.render =
                mdoc_pii::Review::restore_names(review.clone(), &document.markdown, door, 0)
                    .ok()
                    .map(|review| {
                        let mut render = review.render(&document.markdown);
                        render.sort_by_key(|(range, _)| range.start);
                        render
                    });
        }
        Ok(known)
    }
}

impl Vault {
    /// The groups of `owner`'s `table` that another document of `owner`
    /// hides or a reply of `owner` names now, by shown id; `None` while
    /// a record does not open, as it may. Read from the summaries after
    /// taking in what other handles stored, never this handle's copy
    /// (Decision 77); `.lock` held.
    fn hidden_elsewhere(
        &self,
        document: &Document,
        owner: &Owner,
        table: &NamesTable,
    ) -> Result<Option<std::collections::HashSet<String>>, VaultError> {
        self.rescan()?;
        let state = self.state();
        if !state.manifest.documents.damaged.is_empty()
            || !state.manifest.replies.damaged.is_empty()
        {
            return Ok(None);
        }
        let in_owner = |id: &str| match owner {
            Owner::Project(project) => (state.manifest.documents.ok.get(id))
                .is_some_and(|entry| entry.summary.project.as_deref() == Some(project.as_str())),
            Owner::Document(own) => id == own.as_str(),
        };
        let documents = (state.manifest.documents.ok.values())
            .map(|entry| &entry.summary)
            .filter(|summary| summary.id != document.id && in_owner(&summary.id))
            .flat_map(|summary| &summary.hidden);
        // Every reply of the owner: a Project's own, and those of the
        // documents in it now, whichever member it was pasted in.
        let replies = (state.manifest.replies.ok.values())
            .map(|entry| &entry.summary)
            .filter(|summary| match (&summary.owner, owner) {
                (ReplyOwner::Project(of), Owner::Project(project)) => of == project.as_str(),
                (ReplyOwner::Project(_), Owner::Document(_)) => false,
                (ReplyOwner::Document(of), _) => in_owner(of),
            })
            .flat_map(|summary| &summary.names);
        Ok(Some(
            (documents.chain(replies))
                .filter_map(|id| table.shown_id(id).map(str::to_string))
                .collect(),
        ))
    }

    /// Whether `document`, as stored, is Ready now: the connector's
    /// receipt reads again a text that sends `left_off` wordings, as one
    /// another document began to name since stops it; `.lock` held.
    pub(super) fn still_ready(&self, document: &Document) -> Result<bool, VaultError> {
        Ok(document.readiness(&self.known_of(document)?) == Readiness::Ready)
    }
}

/// The one outbound check: `document`'s readiness against `known`, the
/// names its owner held when it was read.
pub(super) fn checked_for_ai(mut document: Document, known: &Known) -> Result<AiText, Readiness> {
    match document.readiness(known) {
        Readiness::Ready => {}
        not => return Err(not),
    }
    // Its names as they show now; the stored text stays (Decision 54).
    // Ready, its review opened.
    let render = known.render.as_deref().unwrap_or_default();
    document.markdown = rendered::<()>(&document.markdown, render, &[]).0;
    // The aliases a reopened document relinks as applied, as the editor's
    // Copy for AI names them.
    let names = RestoreMap::from_names(known.views());
    let note = mdoc_pii::handoff::note_for(names.exact_aliases(&document.markdown));
    Ok(AiText {
        note,
        markdown: document.markdown,
    })
}

#[cfg(test)]
mod connector_read;

/// `seconds` since the Unix epoch as a Gregorian date in UTC,
/// "2026-11-25"; independent of locale and OS access.
fn utc_date(seconds: u64) -> String {
    let days = (seconds / 86_400).min(i32::MAX as u64) as i64 + 719_468;
    let era = days / 146_097;
    let doe = days - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use crate::names::Owner;
    use crate::{
        NewDocument, NewProject, Readiness, Vault, VaultError,
        records::{DocumentOrigin, SourceKind},
    };
    use mdoc_pii::{Category, names::Names};
    use std::{cell::RefCell, fs::TryLockError, sync::mpsc};

    type Meanwhile = Box<dyn FnOnce()>;

    thread_local! {
        /// Run once between `text_for_ai`'s read of the Document and its
        /// read of the Project's names.
        static BETWEEN: RefCell<Option<Meanwhile>> = RefCell::new(None);
    }

    pub(super) fn between_reads() {
        if let Some(meanwhile) = BETWEEN.with(|slot| slot.borrow_mut().take()) {
            meanwhile();
        }
    }

    /// A new Person in `owner`'s table, named `wording`, under the next
    /// alias.
    fn name(vault: &Vault, owner: &Owner, wording: &str) {
        (vault.names(owner).unwrap())
            .new_name(Category::Person, &[wording], None)
            .unwrap();
    }

    /// #1198: another handle takes a name out of the text and then forgets
    /// its identity while `text_for_ai` is between its two reads. Read at
    /// one moment, the document is never Ready: it still holds the name
    /// against the old names, and it changed since its review against the
    /// new ones. Without the lock, the old text met the new names and left
    /// with the name as written.
    #[test]
    fn a_write_between_the_two_reads_waits_for_the_check() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("vault");
        let vault = Vault::open(&root, &[7; 32]).unwrap();
        let project = (vault.create_project(NewProject {
            name: "Case".into(),
            ..NewProject::default()
        }))
        .unwrap()
        .id;
        let owner = Owner::Project(project.clone());
        name(&vault, &owner, "Anna Petrova");
        let letter = (vault.create_document(NewDocument {
            project: Some(project.clone()),
            title: "Letter".into(),
            source_kind: SourceKind::Text,
            origin: DocumentOrigin::Ordinary,
            markdown: "PERSON_1 met Boris Ivanov.".into(),
        }))
        .unwrap()
        .id;
        (vault.update_document(&letter, |d| {
            d.scanned = true;
            d.set_ready(true);
        }))
        .unwrap();
        name(&vault, &owner, "Boris Ivanov");
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::NamesNotReplaced(1)
        );

        // The other handle opens now: opening takes the lock too. Between
        // the reads it tries the lock without waiting: free, it writes at
        // once, as any writer would without the lock; held, it writes once
        // the check lets go. Either way the hook returns only once it knows.
        let (go, start) = mpsc::channel::<()>();
        let (tried, outcome) = mpsc::channel::<bool>();
        let (opened, ready) = mpsc::channel::<()>();
        let writer = {
            let (root, letter, project) = (root.clone(), letter.clone(), project.clone());
            std::thread::spawn(move || {
                let other = Vault::open(&root, &[7; 32]).unwrap();
                opened.send(()).unwrap();
                start.recv().unwrap();
                let free = {
                    let file = other.access.lock_file.lock().unwrap();
                    match file.try_lock() {
                        Ok(()) => {
                            file.unlock().unwrap();
                            true
                        }
                        Err(TryLockError::WouldBlock) => false,
                        Err(TryLockError::Error(error)) => panic!("{error}"),
                    }
                };
                if !free {
                    tried.send(false).unwrap();
                }
                (other.update_document(&letter, |d| d.markdown = "PERSON_1 met PERSON_2.".into()))
                    .unwrap();
                let door = other.names(&Owner::Project(project)).unwrap();
                door.forget(&door.alias_holder("PERSON_2").unwrap())
                    .unwrap();
                if free {
                    tried.send(true).unwrap();
                }
            })
        };
        ready.recv().unwrap();
        BETWEEN.with(|slot| {
            *slot.borrow_mut() = Some(Box::new(move || {
                go.send(()).unwrap();
                outcome.recv().unwrap();
            }))
        });
        let sent = vault.text_for_ai(&letter);
        writer.join().unwrap();
        assert!(
            matches!(sent, Err(VaultError::NotReady(_))),
            "handed out across two moments: {sent:?}"
        );
        assert_eq!(
            vault.readiness(&letter).unwrap(),
            Readiness::ChangedSinceReview
        );
    }

    /// A hand copy is checked against the names readiness checks: the
    /// Project's, or an Unfiled Document's own; excluded from AI or not.
    #[test]
    fn known_identities_are_the_names_readiness_checks() {
        let temp = tempfile::tempdir().unwrap();
        let vault = Vault::open(temp.path().join("vault"), &[7; 32]).unwrap();
        let project = (vault.create_project(NewProject {
            name: "Case".into(),
            ..NewProject::default()
        }))
        .unwrap()
        .id;
        let owner = Owner::Project(project.clone());
        name(&vault, &owner, "Anna Petrova");
        let new = |project: Option<String>| {
            (vault.create_document(NewDocument {
                project,
                title: "Letter".into(),
                source_kind: SourceKind::Text,
                origin: DocumentOrigin::Ordinary,
                markdown: "Anna Petrova met Boris Ivanov.".into(),
            }))
            .unwrap()
            .id
        };
        let filed = new(Some(project));
        (vault.update_document(&filed, |d| d.exclude_from_ai = true)).unwrap();
        let unfiled = new(None);
        name(&vault, &Owner::Document(unfiled.clone()), "Boris Ivanov");
        let originals = |id: &str| -> Vec<String> {
            (vault.known_identities(id).unwrap().into_iter())
                .flat_map(|i| i.wordings)
                .map(|(_, o)| o.to_string())
                .collect()
        };
        assert_eq!(originals(&filed), ["Anna Petrova"]);
        assert_eq!(originals(&unfiled), ["Boris Ivanov"]);
        assert!(vault.known_identities("missing").is_err());
    }
}
