//! What a Document handed out to AI (#1776; docs/specs/names-replies.md,
//! What was handed out): for each handoff, the aliases its text carried and
//! the name each read then, so a late reply can tell the name an alias
//! meant from the one a move's destination gives it now.
//!
//! Stored as one sealed file per Document, `docs/<id>/handoffs.enc`, so it
//! goes with the Document's folder when that is deleted. It sits outside
//! the manifest and bumps no revision: recording a handoff disturbs no open
//! tab's save and no connector read. It holds ids and aliases only: no
//! text, wording, title or time. A Vault from before it has no such file,
//! which reads as nothing handed out.
use super::{
    Vault, WriteLock,
    readiness::{checked_for_ai, shown_occurrences},
};
use crate::{
    ObjectKind, VaultError, is_id,
    manifest::handoffs_path,
    names::{self, Owner, TableReplies},
    records::{Document, HandedAlias, Handoff, SharedFrom},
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

/// The file: handoffs oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct HandoffsFile {
    #[serde(default)]
    pub(crate) handoffs: Vec<Handoff>,
}

impl Vault {
    /// What Copy for AI, Share and the shelf hand out for the Document
    /// `id`: [`Self::text_for_ai`]'s text, checked as it checks it, with
    /// the aliases it carries recorded as one handoff in the same moment,
    /// under the write lock. A handoff carrying the same aliases from the
    /// same Project as one already recorded is not recorded again. Refused
    /// as `text_for_ai` refuses, and then nothing is recorded.
    pub fn hand_out(&self, id: &str) -> Result<String, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let lock = self.write_lock()?;
        let document = self.document(id)?;
        let project = document.project.clone();
        let owner = match &project {
            Some(project) => Owner::Project(project.clone()),
            None => Owner::Document(document.id.clone()),
        };
        let (document, known) = self.checkable(document)?;
        let table = names::read_table(&self.access, &owner)?;
        let shown = shown_occurrences(&document, &known, &table);
        let checked = checked_for_ai(document, &known).map_err(VaultError::NotReady)?;
        let aliases = table.handed_aliases(&checked.markdown, &shown);
        if !aliases.is_empty() {
            self.record_handoff(&lock, id, project, aliases)?;
        }
        Ok(checked.note + &checked.markdown)
    }

    /// The Document `id`'s handoffs, oldest first: each alias with the
    /// name it reads where the Document is now. None for a Document never
    /// handed out, or one from before handoffs were recorded.
    pub fn handoffs(&self, id: &str) -> Result<Vec<Handoff>, VaultError> {
        if !is_id(id) {
            return Err(VaultError::InvalidId);
        }
        let _lock = self.access.lock_unless_held()?;
        // A Document that is gone has none.
        self.document(id)?;
        Ok(self.handoffs_file(id)?.handoffs)
    }

    /// Where a reply to text shared from `from` came from (#1781;
    /// docs/specs/names-replies.md, Where an alias came from), read with
    /// the table it restores from now, under `.lock`:
    /// each alias the handoffs of that table's documents carried, with the
    /// one name every handoff reads it as now, `None` where they disagree
    /// or it names no one. A move's entry reads as its name while that
    /// name holds the alias, else as no one, so text nobody recorded never
    /// restores the name a move's collision gave that alias. It gives way
    /// to its own document's copies of that alias, votes with every other
    /// handoff, and counts for a reply from its own document or from its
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
        for member in &members {
            let handoffs = self.handoffs_file(member)?.handoffs;
            // A document's move entry gives way only to its own copies of
            // that alias made before it, oldest first: what it handed out
            // says what its text meant. A later copy gave the alias out
            // again where the document went, and votes beside it (#1809).
            let mut own: HashSet<&str> = HashSet::new();
            let mut votes: Vec<(String, Option<NameId>)> = Vec::new();
            let theirs = matches!(from, SharedFrom::Document(id) if id == member);
            for handoff in &handoffs {
                if !handoff.moved {
                    own.extend(handoff.aliases.iter().map(|a| a.alias.as_str()));
                    // A copy made outside this Project speaks for its own
                    // document's replies; for the others it names no one
                    // where this Project's holder disagrees (#1818).
                    let elsewhere = project.is_some_and(|p| handoff.project.as_deref() != Some(p));
                    votes.extend(handoff.aliases.iter().map(|a| {
                        let name = (a.name.clone()).filter(|id| {
                            theirs || !elsewhere || agrees(reads_as(&a.alias), id) != Some(false)
                        });
                        (a.alias.clone(), name)
                    }));
                    continue;
                }
                // A move's entry speaks for its own document's text: a
                // reply pasted into another member reads that member's.
                if matches!(from, SharedFrom::Document(id) if id != member) {
                    continue;
                }
                for alias in (handoff.aliases.iter()).filter(|a| !own.contains(a.alias.as_str())) {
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
        }
        Ok(Origin {
            handed,
            unread: false,
        })
    }

    /// The places `markdown` was most likely shared from, by its
    /// handoffs alone (#1781): the Projects and Unfiled documents whose
    /// handoffs carried the most of the aliases it shows, at least one.
    /// More than one is a tie nobody may guess through; none, a reply to
    /// text no recorded handoff carried.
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
            let mut handed: HashSet<String> = HashSet::new();
            for member in &members {
                let file = self.handoffs_file(member)?;
                let sent = file.handoffs.into_iter().filter(|h| !h.moved);
                handed.extend(sent.flat_map(|h| h.aliases).map(|a| a.alias));
            }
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

    fn record_handoff(
        &self,
        _lock: &WriteLock<'_>,
        document: &str,
        project: Option<String>,
        aliases: Vec<HandedAlias>,
    ) -> Result<(), VaultError> {
        let mut file = self.handoffs_file(document)?;
        let same = |handoff: &Handoff| {
            !handoff.moved
                && handoff.project == project
                && handoff.aliases.len() == aliases.len()
                && (aliases.iter()).all(|alias| handoff.aliases.contains(alias))
        };
        if file.handoffs.iter().any(same) {
            return Ok(());
        }
        file.handoffs.push(Handoff {
            id: crate::new_id()?,
            project,
            aliases,
            moved: false,
        });
        let json = serde_json::to_vec(&file).map_err(io::Error::from)?;
        let path = handoffs_path(&self.root, document);
        self.write_object(ObjectKind::Handoffs, document, &path, &json)?;
        Ok(())
    }

    /// The handoffs file of `document` as stored; an empty one when there
    /// is none.
    pub(in crate::vault) fn handoffs_file(
        &self,
        document: &str,
    ) -> Result<HandoffsFile, VaultError> {
        let damaged = || VaultError::Damaged {
            kind: ObjectKind::Handoffs,
            id: document.to_string(),
        };
        let mut file = match File::open(handoffs_path(&self.root, document)) {
            Ok(file) => file,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(HandoffsFile::default()),
            Err(e) => return Err(e.into()),
        };
        let bytes = match read_limited(&mut file) {
            Ok(bytes) => bytes,
            Err(Unseal::Io(e)) => return Err(e.into()),
            Err(_) => return Err(damaged()),
        };
        let plain = (self.access.sealer)
            .open(ObjectKind::Handoffs, document, &bytes)
            .map_err(|_| damaged())?;
        serde_json::from_slice(&plain).map_err(|_| damaged())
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
