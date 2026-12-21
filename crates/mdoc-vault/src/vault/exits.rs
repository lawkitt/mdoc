//! Every exit (#1955 decisions 7, 8 and 14; docs/specs/names-replies.md,
//! What was handed out): [`Vault::exit`] reads the text, the owner's table
//! and the review's marks under the write lock, checks a blocking exit and
//! records the aliases the text carried in the same moment.
//!
//! A record is kept twice, in one commit: in its owner's file
//! (`records/<project id>.enc`, or the document's own while Unfiled) and in
//! its document's (`docs/<id>/records.enc`), so it goes with the
//! document's folder when that is deleted and stays with the Project when
//! the document leaves. Only a delete removes one. The files sit outside
//! the manifest and bump no revision: an exit disturbs no open tab's save
//! and no connector read. They hold ids and aliases only: no text,
//! wording, title or time.
use super::{
    Access, Vault, WriteLock,
    activity::AiActivity,
    commit::Entry,
    readiness::{ReadAt, Readiness, checked_for_ai, shown_occurrences},
};
use crate::{
    ObjectKind, VaultError, exits, is_id,
    manifest::{project_records_path, records_path},
    names::{self, Owner},
    records::{Document, ExitRecord, HandedAlias, SharedFrom},
    replies::{self, Votes},
    seal::{Unseal, read_limited},
};
use mdoc_pii::{names::NameView, restore::alias_key};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io,
};

/// A record file: its records, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct RecordsFile {
    #[serde(default)]
    pub(crate) records: Vec<ExitRecord>,
}

/// One way text leaves mdoc (#1955 decision 7). The blocking ones are
/// refused while the text holds a known word the user did not mark, and
/// then nothing is recorded; the others always leave.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Exit<'a> {
    /// Copy for AI, Share, the shelf's copy and drag: Document `document`
    /// as stored, rendered and checked ([`Vault::text_for_ai`]). Blocking.
    Copy { document: &'a str },
    /// A connected AI app's read of Document `document` of Project
    /// `project`, or its part `part`, as [`Vault::text_for_ai_in`] checked
    /// it `at`: `text` is what it hands out. Noted in the Project's AI
    /// activity too, only while neither record nor the table changed since.
    Connector {
        project: &'a str,
        app: &'a str,
        document: &'a str,
        part: Option<usize>,
        at: ReadAt,
        text: &'a str,
        /// The app's request id, once it gives one (milestone 13).
        request: Option<String>,
    },
    /// Replace Known Names in Clipboard from Document `document`: `text`
    /// with each wording its table knows replaced (#1955 Q3). Blocking.
    /// `placed`: the aliases the document shows as it is open
    /// (`mdoc_pii::Review::placed_aliases`), the only others of `text` it
    /// records.
    Clipboard {
        document: &'a str,
        text: &'a str,
        placed: &'a HashSet<String>,
    },
    /// A hand copy, Copy text or Export text from Document `document`:
    /// `text` leaves as it is; `placed` as for the clipboard. Never refused.
    AsIs {
        document: &'a str,
        text: &'a str,
        placed: &'a HashSet<String>,
    },
}

impl Exit<'_> {
    fn document(&self) -> &str {
        match self {
            Self::Copy { document }
            | Self::Connector { document, .. }
            | Self::Clipboard { document, .. }
            | Self::AsIs { document, .. } => document,
        }
    }
}

/// What left at an exit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exited {
    /// The text, a note before Copy for AI's.
    pub text: String,
    /// Replace Known Names in Clipboard: how many wordings it replaced.
    pub replaced: usize,
    /// A connected app's read: its line of the Project's AI activity.
    pub read: Option<AiActivity>,
}

/// The table a document's text reads: its Project's, else its own.
fn owner_of(document: &Document) -> Owner {
    match &document.project {
        Some(project) => Owner::Project(project.clone()),
        None => Owner::Document(document.id.clone()),
    }
}

impl Vault {
    /// `exit`, under the write lock: the text checked as a blocking exit
    /// is, and the aliases it carries recorded in the same moment. A
    /// refusal records nothing. `Ok(None)`: a connected app's read whose
    /// document, Project or table changed since it was checked; nothing
    /// leaves, and the app reads again.
    pub fn exit(&self, exit: Exit<'_>) -> Result<Option<Exited>, VaultError> {
        if !is_id(exit.document()) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let mut replaced = 0;
        let (owner, document, text, aliases, read, request) = match exit {
            Exit::Copy { document } => {
                let document = self.document(document)?;
                let owner = owner_of(&document);
                let (document, known) = self.checkable(document)?;
                let table = names::read_table(&self.access, &owner)?;
                let shown = shown_occurrences(&document, &known, &table);
                let id = document.id.clone();
                let checked = checked_for_ai(document, &known).map_err(VaultError::NotReady)?;
                let before = self.handed_before(&id)?;
                let none = HashSet::new();
                let aliases = exits::carried(&table, &checked.markdown, &shown, &none, &before);
                (
                    owner,
                    id,
                    checked.note + &checked.markdown,
                    aliases,
                    None,
                    None,
                )
            }
            Exit::Connector {
                project,
                app,
                document,
                part,
                at,
                text,
                request,
            } => {
                let Some(read) = self.read_noted(&lock, project, app, document, part, at)? else {
                    return Ok(None);
                };
                let owner = Owner::Project(project.to_string());
                let table = names::read_table(&self.access, &owner)?;
                let (stored, known) = self.checkable(self.document(document)?)?;
                let placed = (shown_occurrences(&stored, &known, &table).iter())
                    .filter_map(|(_, id)| Some(table.name(id)?.alias.clone()))
                    .collect();
                let before = self.handed_before(document)?;
                let aliases = exits::carried(&table, text, &[], &placed, &before);
                (
                    owner,
                    document.to_string(),
                    text.to_string(),
                    aliases,
                    Some(read),
                    // A connector's read, its request's id empty until
                    // milestone 13 gives a delivery one (correction 7).
                    Some(request.unwrap_or_default()),
                )
            }
            Exit::Clipboard {
                document,
                text,
                placed,
            } => {
                let owner = owner_of(&self.document(document)?);
                let table = names::read_table(&self.access, &owner)?;
                let before = self.handed_before(document)?;
                let done = exits::clipboard(&table, text, placed, &before)
                    .map_err(|count| VaultError::NotReady(Readiness::NamesNotReplaced(count)))?;
                replaced = done.count;
                (
                    owner,
                    document.to_string(),
                    done.text,
                    done.aliases,
                    None,
                    None,
                )
            }
            Exit::AsIs {
                document,
                text,
                placed,
            } => {
                let owner = owner_of(&self.document(document)?);
                let table = names::read_table(&self.access, &owner)?;
                let before = self.handed_before(document)?;
                let aliases = exits::carried(&table, text, &[], placed, &before);
                (
                    owner,
                    document.to_string(),
                    text.to_string(),
                    aliases,
                    None,
                    None,
                )
            }
        };
        self.record_exit(&lock, &owner, &document, aliases, request)?;
        Ok(Some(Exited {
            text,
            replaced,
            read,
        }))
    }

    /// What a hand copy of `text` from Document `document` carries, read
    /// now: the owner it leaves under and each alias with the name it
    /// reads there. A copy that records later, off the thread that made
    /// it, records this ([`Self::record_read`]): a move, a rename or another
    /// exit landing before its write never changes whom its aliases name
    /// (review of #2014, finding 7).
    pub fn read_exit(
        &self,
        document: &str,
        text: &str,
        placed: &HashSet<String>,
    ) -> Result<(Owner, Vec<HandedAlias>), VaultError> {
        let _lock = self.access.lock_unless_held()?;
        let owner = owner_of(&self.document(document)?);
        let table = names::read_table(&self.access, &owner)?;
        let before = self.handed_before(document)?;
        let aliases = exits::carried(&table, text, &[], placed, &before);
        Ok((owner, aliases))
    }

    /// Records the aliases [`Self::read_exit`] read, under the owner it
    /// read them under: [`VaultError::NotFound`], and nothing written, when
    /// the Document or that Project was deleted since (reader S on #2014).
    pub fn record_read(
        &self,
        document: &str,
        owner: &Owner,
        aliases: Vec<HandedAlias>,
    ) -> Result<(), VaultError> {
        if !is_id(document) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        self.document(document)?;
        if let Owner::Project(project) = owner {
            self.project(project)?;
        }
        self.record_exit(&lock, owner, document, aliases, None)
    }

    /// The exits Document `document` made before its first save, each the
    /// aliases [`exits::carried`] read then, whose ids its first save kept:
    /// recorded now, each as made where the document was as it left. One
    /// from before it joined a Project is made under the document alone, as
    /// one of an Unfiled document moved there later is.
    pub fn record_unsaved(
        &self,
        document: &str,
        exits: &[exits::Unsaved],
    ) -> Result<(), VaultError> {
        if !is_id(document) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let home = self.document(document)?.project;
        for exit in exits {
            let owner = match &exit.project {
                Some(project) if home.as_ref() == Some(project) => Owner::Project(project.clone()),
                _ => Owner::Document(document.to_string()),
            };
            self.record_exit(&lock, &owner, document, exit.aliases.clone(), None)?;
        }
        Ok(())
    }

    /// The Document `id`'s exit records, oldest first: each alias with the
    /// name it read under the table it was made under.
    pub fn records(&self, id: &str) -> Result<Vec<ExitRecord>, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let _lock = self.access.lock_unless_held()?;
        // A Document that is gone has none.
        self.document(id)?;
        Ok(self.access.records_file(ObjectKind::Records, id)?.records)
    }

    /// The exit records made under Project `id`, oldest first, those of
    /// documents gone from it since too.
    pub fn project_records(&self, id: &str) -> Result<Vec<ExitRecord>, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let _lock = self.access.lock_unless_held()?;
        self.project(id)?;
        Ok(self
            .access
            .records_file(ObjectKind::ProjectRecords, id)?
            .records)
    }

    /// What a reply to text shared from `from` is read by (#1955 decision
    /// 9; docs/specs/names-replies.md, Where an alias came from), read with
    /// the table it restores from now, under `.lock`: the records of that
    /// table's owner and of the documents it holds now, each once, with
    /// the document `from` names.
    pub fn reply_votes(&self, from: &SharedFrom) -> Result<Votes, VaultError> {
        let _lock = self.access.lock_unless_held()?;
        self.votes_locked(from)
    }

    /// [`Self::reply_votes`], `.lock` held.
    pub(in crate::vault) fn votes_locked(&self, from: &SharedFrom) -> Result<Votes, VaultError> {
        let (owner, document) = match from {
            SharedFrom::Project(id) => (Owner::Project(id.clone()), None),
            SharedFrom::Document(id) => {
                let owner = match self.load_record::<Document>(id)?.project {
                    Some(project) => Owner::Project(project),
                    None => Owner::Document(id.clone()),
                };
                (owner, Some(id.clone()))
            }
        };
        self.owner_votes(owner, document)
    }

    /// The votes of `owner`'s table, for a reply from `document`.
    pub(in crate::vault) fn owner_votes(
        &self,
        owner: Owner,
        document: Option<String>,
    ) -> Result<Votes, VaultError> {
        let members: Vec<String> = match &owner {
            Owner::Project(project) => {
                self.rescan()?;
                (self.documents_in(Some(project)).into_iter())
                    .map(|summary| summary.id)
                    .collect()
            }
            Owner::Document(id) => vec![id.clone()],
        };
        let records = self.access.owner_records(&owner, &members)?;
        Ok(Votes {
            owner: Some(owner),
            document,
            records,
        })
    }

    /// The places `markdown` was most likely shared from, by its exit
    /// records alone (#1781, correction 5): the aliases it shows counted
    /// by the owner each record was made under, a deleted Project's too.
    /// The Projects and Unfiled documents that count the most, at least
    /// one: more than one is a tie nobody may guess through. None: a reply
    /// to text no recorded exit carried, or one with a place to guess wrong
    /// (readers AB and AC on #2027):
    /// - a deleted Project counts as many;
    /// - so does a document by the records made before it was filed, and the
    ///   place is not the Project it is in, or was in as it was deleted;
    /// - the one place does not count a record that carried an alias the
    ///   reply shows as that place's table reads it (reader AD on #2027): a
    ///   custom alias is often a role word several places give to others.
    pub fn reply_places(&self, markdown: &str) -> Result<Vec<SharedFrom>, VaultError> {
        let _lock = self.access.lock_unless_held()?;
        self.rescan()?;
        let projects: HashSet<String> = self.projects().into_iter().map(|p| p.id).collect();
        // Each document with the place that reads its records.
        let documents: HashMap<String, SharedFrom> = (self.documents().into_iter())
            .map(|d| {
                let own = SharedFrom::Document(d.id.clone());
                (d.id, d.project.map_or(own, SharedFrom::Project))
            })
            .collect();
        // Every record once, under its owner, with the places whose replies
        // it votes for: each Project's file, then each document's.
        let mut by_owner: Vec<(Owner, Vec<Counted>)> = Vec::new();
        let files = (projects.iter())
            .map(|id| {
                let place = SharedFrom::Project(id.clone());
                (ObjectKind::ProjectRecords, id, place)
            })
            .chain((documents.iter()).map(|(id, place)| (ObjectKind::Records, id, place.clone())));
        for (kind, id, place) in files {
            for record in self.access.records_file(kind, id)?.records {
                let at = match (by_owner.iter()).position(|(owner, _)| *owner == record.made_under)
                {
                    Some(at) => at,
                    None => {
                        by_owner.push((record.made_under.clone(), Vec::new()));
                        by_owner.len() - 1
                    }
                };
                let kept = &mut by_owner[at].1;
                match kept.iter_mut().find(|(seen, _)| seen.id == record.id) {
                    Some((_, places)) => places.push(place.clone()),
                    None => kept.push((record, vec![place.clone()])),
                }
            }
        }
        let mut best: (usize, Vec<SharedFrom>, Vec<Option<SharedFrom>>) = Default::default();
        let mut every: Vec<Counted> = Vec::new();
        for (owner, kept) in by_owner {
            let place = match &owner {
                Owner::Project(id) => projects
                    .contains(id)
                    .then(|| SharedFrom::Project(id.clone())),
                Owner::Document(id) => (documents.get(id))
                    .filter(|place| matches!(place, SharedFrom::Document(_)))
                    .cloned(),
            };
            let views = match place {
                Some(_) => names::read_table(&self.access, &owner)?.views(),
                None => Vec::new(),
            };
            let (records, places): (Vec<ExitRecord>, Vec<_>) = kept.into_iter().unzip();
            let shown = shown_aliases(&views, &records, markdown);
            every.extend(records.into_iter().zip(places.iter().cloned()));
            if shown.is_empty() {
                continue;
            }
            if shown.len() > best.0 {
                best = (shown.len(), Vec::new(), Vec::new());
            }
            if shown.len() < best.0 {
                continue;
            }
            match (place, &owner) {
                (Some(place), _) => best.1.push(place),
                (None, Owner::Project(_)) => best.2.push(None),
                // Filed since, or deleted: then only the Project it was
                // recorded in still counts it.
                (None, Owner::Document(id)) => best.2.push(match documents.get(id) {
                    Some(home) => Some(home.clone()),
                    None => places.into_iter().flatten().next(),
                }),
            }
        }
        let (_, places, placeless) = best;
        let [place] = places.as_slice() else {
            return Ok(match placeless.is_empty() {
                true => places,
                false => Vec::new(),
            });
        };
        let owner = match place {
            SharedFrom::Project(id) => Owner::Project(id.clone()),
            SharedFrom::Document(id) => Owner::Document(id.clone()),
        };
        let views = names::read_table(&self.access, &owner)?.views();
        let records: Vec<ExitRecord> = every.iter().map(|(record, _)| record.clone()).collect();
        let shown = shown_aliases(&views, &records, markdown);
        let missed = (every.iter())
            .filter(|(record, _)| (record.aliases.iter()).any(|a| shown.contains(&a.alias)))
            .any(|(_, places)| !places.contains(place));
        let counted = !missed && (placeless.iter()).all(|home| home.as_ref() == Some(place));
        Ok(match counted {
            true => places,
            false => Vec::new(),
        })
    }

    /// The writes that hand Project `project`'s records, as it is deleted,
    /// to the file of each other Project their documents are in now: they
    /// stay with that Project once the document is deleted (reader AD on
    /// #2027), as they would had they been made there. A damaged file is
    /// passed over, as the delete passed it over before (reader AE): what
    /// can't be read can't be handed on, and the delete still goes ahead.
    /// A record is in one Project's file at a time, so none is there twice.
    pub(super) fn hand_on_records(&self, project: &str) -> Result<Vec<Entry>, VaultError> {
        let projects: HashSet<String> = self.projects().into_iter().map(|p| p.id).collect();
        let homes: HashMap<String, String> = (self.documents().into_iter())
            .filter_map(|d| Some((d.id, d.project.filter(|p| p != project)?)))
            .filter(|(_, home)| projects.contains(home))
            .collect();
        let readable = |id: &str| match self.access.records_file(ObjectKind::ProjectRecords, id) {
            Err(VaultError::Damaged { .. }) => Ok(None),
            read => read.map(Some),
        };
        let Some(own) = readable(project)? else {
            return Ok(Vec::new());
        };
        let mut handed: Vec<(String, Vec<ExitRecord>)> = Vec::new();
        for record in own.records {
            let Some(home) = (record.document.as_ref()).and_then(|d| homes.get(d)) else {
                continue;
            };
            match handed.iter_mut().find(|(at, _)| at == home) {
                Some((_, records)) => records.push(record),
                None => handed.push((home.clone(), vec![record])),
            }
        }
        let mut entries = Vec::new();
        for (home, records) in handed {
            let Some(mut file) = readable(&home)? else {
                continue;
            };
            file.records.extend(records);
            entries.push(Entry::Put {
                kind: ObjectKind::ProjectRecords,
                id: home,
                plain: serde_json::to_vec(&file).map_err(io::Error::from)?,
            });
        }
        Ok(entries)
    }

    /// The aliases `document`'s recorded exits handed out, in its own file:
    /// a move takes them along.
    fn handed_before(&self, document: &str) -> Result<Vec<HandedAlias>, VaultError> {
        let file = self.access.records_file(ObjectKind::Records, document)?;
        Ok((file.records.into_iter())
            .flat_map(|record| record.aliases)
            .collect())
    }

    /// Records the aliases an exit from `document` carried under `owner`,
    /// in its document's file and, in a Project, the Project's, as one
    /// commit: of one made before the document was filed, the Project it is
    /// in now, whose replies then count it though the document is deleted
    /// (reader AC on #2027). A record equal to one a file keeps is not added
    /// there.
    fn record_exit(
        &self,
        lock: &WriteLock<'_>,
        owner: &Owner,
        document: &str,
        aliases: Vec<HandedAlias>,
        request: Option<String>,
    ) -> Result<(), VaultError> {
        if aliases.is_empty() {
            return Ok(());
        }
        let record = ExitRecord {
            id: crate::new_id()?,
            made_under: owner.clone(),
            document: Some(document.to_string()),
            aliases,
            request,
        };
        let same = |kept: &ExitRecord| {
            kept.made_under == record.made_under
                && kept.document == record.document
                && kept.request == record.request
                && kept.aliases.len() == record.aliases.len()
                && (record.aliases.iter()).all(|alias| kept.aliases.contains(alias))
        };
        let mut files = vec![(ObjectKind::Records, document)];
        let home = match owner {
            Owner::Project(project) => Some(project.clone()),
            Owner::Document(_) => self.document(document)?.project,
        };
        if let Some(project) = &home {
            files.push((ObjectKind::ProjectRecords, project));
        }
        let mut entries = Vec::new();
        for (kind, id) in files {
            let mut file = self.access.records_file(kind, id)?;
            if file.records.iter().any(same) {
                continue;
            }
            file.records.push(record.clone());
            entries.push(Entry::Put {
                kind,
                id: id.to_string(),
                plain: serde_json::to_vec(&file).map_err(io::Error::from)?,
            });
        }
        if !entries.is_empty() {
            self.commit(lock, entries)?;
        }
        Ok(())
    }
}

impl Access {
    /// The record file of `kind` ([`ObjectKind::Records`] of a document,
    /// [`ObjectKind::ProjectRecords`] of a Project) and `id` as stored; an
    /// empty one when there is none.
    pub(crate) fn records_file(
        &self,
        kind: ObjectKind,
        id: &str,
    ) -> Result<RecordsFile, VaultError> {
        let damaged = || VaultError::Damaged {
            kind,
            id: id.to_string(),
        };
        let path = match kind {
            ObjectKind::ProjectRecords => project_records_path(&self.root, id),
            _ => records_path(&self.root, id),
        };
        let mut file = match File::open(path) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(RecordsFile::default()),
            Err(e) => return Err(e.into()),
        };
        let bytes = match read_limited(&mut file) {
            Ok(bytes) => bytes,
            Err(Unseal::Io(e)) => return Err(e.into()),
            Err(_) => return Err(damaged()),
        };
        let plain = (self.sealer)
            .open(kind, id, &bytes)
            .map_err(|_| damaged())?;
        serde_json::from_slice(&plain).map_err(|_| damaged())
    }

    /// The records of `owner`'s table: its own file's, oldest first, then
    /// those of the documents in `members` it lacks, each once (#1955
    /// correction 2). An Unfiled document's own file is its owner's.
    pub(crate) fn owner_records(
        &self,
        owner: &Owner,
        members: &[String],
    ) -> Result<Vec<ExitRecord>, VaultError> {
        let own = match owner {
            Owner::Project(project) => (ObjectKind::ProjectRecords, project.as_str()),
            Owner::Document(id) => (ObjectKind::Records, id.as_str()),
        };
        let files = std::iter::once(own)
            .chain((members.iter()).map(|member| (ObjectKind::Records, member.as_str())));
        let mut seen: HashSet<String> = HashSet::new();
        let mut records = Vec::new();
        for (kind, id) in files {
            for record in self.records_file(kind, id)?.records {
                if seen.insert(record.id.clone()) {
                    records.push(record);
                }
            }
        }
        Ok(records)
    }
}

/// A record and the places whose replies it votes for.
type Counted = (ExitRecord, Vec<SharedFrom>);

/// The aliases `records`, one owner's, carried that `markdown` shows, each
/// once: read as a reply to that owner is ([`replies::read`]), a loose
/// spelling as its alias, over `names`, its table, or none when it has no
/// place now. One also counts as written.
fn shown_aliases(names: &[NameView], records: &[ExitRecord], markdown: &str) -> HashSet<String> {
    let votes = Votes {
        records: records.to_vec(),
        ..Votes::default()
    };
    let read: HashSet<String> = (replies::read(names, &votes, markdown, &[]).into_iter())
        .filter_map(|(range, _)| markdown.get(range))
        .map(|written| alias_key(names, written))
        .collect();
    (records.iter().flat_map(|record| &record.aliases))
        .map(|handed| &handed.alias)
        .filter(|alias| read.contains(&alias_key(names, alias)) || shows(markdown, alias))
        .cloned()
        .collect()
}

/// Whether `markdown` shows `alias` as written, as a word of its own: no
/// letter, digit or underscore right before or after it.
fn shows(markdown: &str, alias: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    (markdown.match_indices(alias)).any(|(at, _)| {
        !word(markdown[..at].chars().next_back())
            && !word(markdown[at + alias.len()..].chars().next())
    })
}
