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
use crate::{VaultError, mapping::Mapping, records::Document};
use mdoc_pii::restore::{ExportedIdentity, RestoreMap};
use sha2::Digest;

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

    /// Its readiness against `mapping`, the names its Project knows now.
    /// Saved Ready unscanned, it counts only once the user checked its
    /// names (item 48): one saved by hand below the floor before that
    /// check existed is not Ready.
    fn readiness(&self, mapping: &Mapping) -> Readiness {
        let Some(saved) = self.ready_fingerprint.as_deref() else {
            return Readiness::NotReviewed;
        };
        if !self.scanned && !self.names_checked_by_hand {
            return Readiness::NotReviewed;
        }
        match known_names(self, mapping).known_names(&self.markdown) {
            0 if saved == fingerprint(&self.markdown) => Readiness::Ready,
            0 => Readiness::ChangedSinceReview,
            missed => Readiness::NamesNotReplaced(missed),
        }
    }
}

/// The names `mapping` knows as `document` reads them: without the wordings
/// it took off as Not a name that the mapping keeps for another Document's
/// sake, as it reopens without them.
fn known_names(document: &Document, mapping: &Mapping) -> RestoreMap {
    RestoreMap::new(known_identities(document, mapping))
}

/// [`known_names`]' identities.
fn known_identities(document: &Document, mapping: &Mapping) -> Vec<ExportedIdentity> {
    let left_off = mapping.not_names_of(&document.id);
    (mapping.exported().into_iter())
        .filter_map(|mut identity| {
            let id = identity.id.clone();
            (identity.originals)
                .retain(|o| !left_off.iter().any(|(i, w)| *i == id && w == o.as_ref()));
            (!identity.originals.is_empty()).then_some(identity)
        })
        .collect()
}

impl Vault {
    /// The names [`Self::readiness`] checks the Document `id` against: its
    /// Project's, or its own mapping's while Unfiled, without the wordings
    /// it took off as Not a name. A selection copied by hand is checked
    /// against them (`mdoc_pii::selection`); excluded from AI does not stop
    /// that. The Document and the names are read under the write lock, so
    /// they are one moment's (#1198).
    pub fn known_identities(&self, id: &str) -> Result<Vec<ExportedIdentity>, VaultError> {
        let (document, mapping) = {
            let _lock = self.held_lock()?;
            let document = self.document(id)?;
            let mapping = self.mapping_of(&document)?;
            (document, mapping)
        };
        Ok(known_identities(&document, &mapping))
    }

    /// Whether the Document `id`, as stored, may leave for an AI now:
    /// checked against the names its Project, or its own mapping while
    /// Unfiled, holds now. Writes nothing. A Project that does not open
    /// fails the check with its error.
    pub fn readiness(&self, id: &str) -> Result<Readiness, VaultError> {
        let document = self.document(id)?;
        let mapping = self.mapping_of(&document)?;
        Ok(document.readiness(&mapping))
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
        let (document, mapping) = {
            let _lock = self.held_lock()?;
            let document = self.document(id)?;
            #[cfg(test)]
            tests::between_reads();
            self.checkable(document)?
        };
        match checked_for_ai(document, &mapping) {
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
        let (document, mapping, at) = {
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
            let names = self.names_revision(project)?;
            let project = self.project(project)?;
            let at = ReadAt {
                document: document.revision,
                project: project.revision,
                names,
            };
            (document, project.mapping, at)
        };
        let chars = document.markdown.chars().count();
        let words = document.markdown.split_whitespace().count();
        Ok(AiRead {
            checked: checked_for_ai(document, &mapping),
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

    /// `document` and the names its Project holds now, unless it is
    /// excluded from AI.
    fn checkable(&self, document: Document) -> Result<(Document, Mapping), VaultError> {
        if document.exclude_from_ai {
            return Err(VaultError::ExcludedFromAi);
        }
        let mapping = self.mapping_of(&document)?;
        Ok((document, mapping))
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

    /// The mapping `document`'s names live in: its Project's as stored now,
    /// or its own while Unfiled.
    fn mapping_of(&self, document: &Document) -> Result<Mapping, VaultError> {
        match &document.project {
            Some(project) => Ok(self.project(project)?.mapping),
            None => Ok(document.mapping.clone()),
        }
    }
}

/// The one outbound check: `document`'s readiness against `mapping`, the
/// names its Project held when it was read.
fn checked_for_ai(document: Document, mapping: &Mapping) -> Result<AiText, Readiness> {
    match document.readiness(mapping) {
        Readiness::Ready => {}
        not => return Err(not),
    }
    // The aliases a reopened document relinks as applied, as the editor's
    // Copy for AI names them.
    let names = RestoreMap::new(mapping.exported());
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
    use crate::{
        NewDocument, NewProject, Readiness, Vault, VaultError,
        records::{DocumentOrigin, SourceKind},
    };
    use mdoc_pii::{Category, restore::ExportedIdentity};
    use std::{cell::RefCell, fs::TryLockError, sync::Arc, sync::mpsc};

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

    fn person(alias: &str, original: &str) -> ExportedIdentity {
        ExportedIdentity {
            id: String::new(),
            absorbed: Vec::new(),
            alias: alias.into(),
            previous: Vec::new(),
            category: Category::Person,
            custom: false,
            originals: vec![Arc::from(original)],
        }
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
        (vault.update_project(&project, |p| {
            p.mapping.merge(&[person("PERSON_1", "Anna Petrova")])
        }))
        .unwrap();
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
        (vault.update_project(&project, |p| {
            p.mapping.merge(&[person("PERSON_2", "Boris Ivanov")])
        }))
        .unwrap();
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
                (other.update_project(&project, |p| {
                    assert!(
                        p.forget_identity(
                            &p.mapping.identity_named("PERSON_2").unwrap().id.clone()
                        )
                    )
                }))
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
        (vault.update_project(&project, |p| {
            p.mapping.merge(&[person("PERSON_1", "Anna Petrova")])
        }))
        .unwrap();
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
        (vault.update_document(&unfiled, |d| {
            d.mapping.merge(&[person("PERSON_1", "Boris Ivanov")])
        }))
        .unwrap();
        let originals = |id: &str| -> Vec<String> {
            (vault.known_identities(id).unwrap().into_iter())
                .flat_map(|i| i.originals)
                .map(|o| o.to_string())
                .collect()
        };
        assert_eq!(originals(&filed), ["Anna Petrova"]);
        assert_eq!(originals(&unfiled), ["Boris Ivanov"]);
        assert!(vault.known_identities("missing").is_err());
    }

    /// A share name's date: the creation day in UTC, across a leap day and
    /// the turn of a century.
    #[test]
    fn a_share_date_is_the_utc_creation_day() {
        assert_eq!(super::utc_date(0), "1970-01-01");
        assert_eq!(super::utc_date(951_782_400), "2000-02-29");
        assert_eq!(super::utc_date(1_795_651_199), "2026-11-25");
        assert_eq!(super::utc_date(1_795_651_200), "2026-11-26");
        assert_eq!(super::utc_date(4_107_542_400), "2100-03-01");
    }
}
