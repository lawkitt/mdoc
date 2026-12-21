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
    names::{self, Owner, TableReplies},
    records::{Document, ExitRecord, HandedAlias, SharedFrom},
    seal::{Unseal, read_limited},
};
use mdoc_pii::{
    names::NameId,
    restore::{Origin, alias_key},
};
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
    Clipboard { document: &'a str, text: &'a str },
    /// A hand copy, Copy text or Export text from Document `document`:
    /// `text` leaves as it is. Never refused.
    AsIs { document: &'a str, text: &'a str },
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
                let aliases = exits::carried(&table, &checked.markdown, &shown);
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
                let aliases = exits::carried(&table, text, &[]);
                (
                    owner,
                    document.to_string(),
                    text.to_string(),
                    aliases,
                    Some(read),
                    request,
                )
            }
            Exit::Clipboard { document, text } => {
                let owner = owner_of(&self.document(document)?);
                let table = names::read_table(&self.access, &owner)?;
                let done = exits::clipboard(&table, text)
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
            Exit::AsIs { document, text } => {
                let owner = owner_of(&self.document(document)?);
                let table = names::read_table(&self.access, &owner)?;
                let aliases = exits::carried(&table, text, &[]);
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

    /// The exits Document `document` made before its first save, each the
    /// aliases [`exits::carried`] read then over its own table, whose ids
    /// its first save kept: recorded now, under the table it joined.
    pub fn record_unsaved(
        &self,
        document: &str,
        exits: Vec<Vec<HandedAlias>>,
    ) -> Result<(), VaultError> {
        if !is_id(document) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let owner = owner_of(&self.document(document)?);
        for aliases in exits {
            self.record_exit(&lock, &owner, document, aliases, None)?;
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

    /// Where a reply to text shared from `from` came from (#1781;
    /// docs/specs/names-replies.md, Where an alias came from), read with
    /// the table it restores from now, under `.lock`:
    /// each alias the exit records of that table carried (its own file's
    /// and its documents'), with the
    /// one name every record reads it as now, `None` where they disagree
    /// or it names no one. A move's entry reads as its name while that
    /// name holds the alias, else as no one, so text nobody recorded never
    /// restores the name a move's collision gave that alias. It gives way
    /// to its own document's copies of that alias, votes with every other
    /// record, and counts for a reply from its own document or from its
    /// Project as a whole.
    pub fn reply_origin(&self, from: &SharedFrom) -> Result<Origin, VaultError> {
        let _lock = self.access.lock_unless_held()?;
        self.origin_locked(from)
    }

    /// [`Self::reply_origin`], `.lock` held.
    pub(in crate::vault) fn origin_locked(&self, from: &SharedFrom) -> Result<Origin, VaultError> {
        let owner = match from {
            SharedFrom::Project(id) => Owner::Project(id.clone()),
            SharedFrom::Document(id) => match self.load_record::<Document>(id)?.project {
                Some(project) => Owner::Project(project),
                None => Owner::Document(id.clone()),
            },
        };
        let members: Vec<String> = match &owner {
            Owner::Project(project) => {
                self.rescan()?;
                (self.documents_in(Some(project)).into_iter())
                    .map(|summary| summary.id)
                    .collect()
            }
            Owner::Document(id) => vec![id.clone()],
        };
        let table = names::read_table(&self.access, &owner)?;
        let shown = |id: &str| table.shown_id(id).map(str::to_string);
        // Whether `holder` here shows as `id`; `None`: there is none.
        let agrees = |holder: Option<&str>, id: &str| {
            let holder = holder.and_then(shown);
            holder.map(|at| shown(id) == Some(at))
        };
        let views = table.views();
        // Whom `alias` reads as here: its holder, else the generated
        // alias's it spells (`alias_key`).
        let reads_as = |alias: &str| {
            (table.alias_holder(alias)).or_else(|| table.alias_holder(&alias_key(&views, alias)))
        };
        let project = match &owner {
            Owner::Project(project) => Some(project.as_str()),
            Owner::Document(_) => None,
        };
        // Each alias with the one name every vote reads it as, else none.
        let vote = |into: &mut HashMap<String, Option<NameId>>, alias: String, name| {
            (into.entry(alias))
                .and_modify(|read| {
                    if *read != name {
                        *read = None;
                    }
                })
                .or_insert(name);
        };
        let mut handed: HashMap<String, Option<NameId>> = HashMap::new();
        // A document's move entry gives way only to its own copies of that
        // alias made before it, oldest first: what it handed out says what
        // its text meant. A later copy gave the alias out again where the
        // document went, and votes beside it (#1809).
        let mut own: HashMap<Option<&str>, HashSet<&str>> = HashMap::new();
        let mut votes: Vec<(String, Option<NameId>)> = Vec::new();
        let records = self.access.owner_records(&owner, &members)?;
        for record in &records {
            let document = record.document.as_deref();
            let theirs = matches!(from, SharedFrom::Document(id) if Some(id.as_str()) == document);
            if !record.moved {
                let own = own.entry(document).or_default();
                own.extend(record.aliases.iter().map(|a| a.alias.as_str()));
                // A copy made outside this Project speaks for its own
                // document's replies; for the others it names no one
                // where this Project's holder disagrees (#1818).
                let elsewhere = project.is_some_and(|p| record.project() != Some(p));
                votes.extend(record.aliases.iter().map(|a| {
                    let name = (a.name.clone()).filter(|id| {
                        theirs || !elsewhere || agrees(reads_as(&a.alias), id) != Some(false)
                    });
                    (a.alias.clone(), name)
                }));
                continue;
            }
            // A move's entry speaks for its own document's text: a reply
            // pasted into another member reads that member's.
            if matches!(from, SharedFrom::Document(_)) && !theirs {
                continue;
            }
            let earlier = own.get(&document);
            let later =
                |a: &&HandedAlias| !earlier.is_some_and(|own| own.contains(a.alias.as_str()));
            for alias in record.aliases.iter().filter(later) {
                // It reads as its name only while that name holds the
                // alias again (an Undo); else as no one.
                let name = (alias.name.clone())
                    .filter(|id| agrees(table.alias_holder(&alias.alias), id) == Some(true));
                votes.push((alias.alias.clone(), name));
            }
        }
        for (alias, name) in votes {
            vote(&mut handed, alias, name);
        }
        Ok(Origin {
            handed,
            unread: false,
        })
    }

    /// The places `markdown` was most likely shared from, by its
    /// exit records alone (#1781): the Projects and Unfiled documents whose
    /// records carried the most of the aliases it shows, at least one.
    /// More than one is a tie nobody may guess through; none, a reply to
    /// text no recorded exit carried.
    pub fn reply_places(&self, markdown: &str) -> Result<Vec<SharedFrom>, VaultError> {
        let _lock = self.access.lock_unless_held()?;
        self.rescan()?;
        let mut places: Vec<(SharedFrom, Owner, Vec<String>)> = Vec::new();
        for project in self.projects() {
            let members = self.documents_in(Some(&project.id));
            let members = members.into_iter().map(|d| d.id).collect();
            let owner = Owner::Project(project.id.clone());
            places.push((SharedFrom::Project(project.id), owner, members));
        }
        for document in self.documents_in(None) {
            let owner = Owner::Document(document.id.clone());
            places.push((
                SharedFrom::Document(document.id.clone()),
                owner,
                vec![document.id],
            ));
        }
        let mut best: (usize, Vec<SharedFrom>) = (0, Vec::new());
        for (place, owner, members) in places {
            let records = self.access.owner_records(&owner, &members)?;
            let sent = records.into_iter().filter(|record| !record.moved);
            let handed: HashSet<String> = sent.flat_map(|r| r.aliases).map(|a| a.alias).collect();
            if handed.is_empty() {
                continue;
            }
            // The aliases it shows, as the reply is read with that place's
            // names (`alias_key`): a loose spelling as its alias, a custom
            // alias held as written as itself (#1814 review).
            let table = names::read_table(&self.access, &owner)?;
            let views = table.views();
            let shown: HashSet<String> =
                (table.name_tokens(markdown, &Origin::default()).into_iter())
                    .filter_map(|token| markdown.get(token.start..token.end))
                    .map(|written| alias_key(&views, written))
                    .collect();
            // A handed alias the table no longer holds counts as written.
            let shown = (handed.iter())
                .filter(|alias| shown.contains(*alias) || shows(markdown, alias))
                .count();
            if shown > 0 && shown >= best.0 {
                if shown > best.0 {
                    best = (shown, Vec::new());
                }
                best.1.push(place);
            }
        }
        Ok(best.1)
    }

    /// Records the aliases an exit from `document` carried under `owner`,
    /// in its document's file and, in a Project, the Project's, as one
    /// commit. A record equal to one a file keeps is not added there.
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
            moved: false,
        };
        let same = |kept: &ExitRecord| {
            !kept.moved
                && kept.made_under == record.made_under
                && kept.document == record.document
                && kept.request == record.request
                && kept.aliases.len() == record.aliases.len()
                && (record.aliases.iter()).all(|alias| kept.aliases.contains(alias))
        };
        let mut files = vec![(ObjectKind::Records, document)];
        if let Owner::Project(project) = owner {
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

    /// The records of `owner`'s table: its own file's and those of the
    /// documents in `members`, each once, document by document in each
    /// file's order, then those of documents gone from it.
    pub(crate) fn owner_records(
        &self,
        owner: &Owner,
        members: &[String],
    ) -> Result<Vec<ExitRecord>, VaultError> {
        let mut seen: HashSet<String> = HashSet::new();
        let mut records = Vec::new();
        for member in members {
            for record in self.records_file(ObjectKind::Records, member)?.records {
                if seen.insert(record.id.clone()) {
                    records.push(record);
                }
            }
        }
        if let Owner::Project(project) = owner {
            for record in self
                .records_file(ObjectKind::ProjectRecords, project)?
                .records
            {
                if seen.insert(record.id.clone()) {
                    records.push(record);
                }
            }
        }
        Ok(records)
    }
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
