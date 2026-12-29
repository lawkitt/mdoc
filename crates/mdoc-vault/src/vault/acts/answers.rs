//! Answers from an AI, saved, changed, read and made Documents.
use super::{Known, NamesFile, leaving, put};
use crate::{
    ObjectKind, VaultError,
    clock::now,
    new_id,
    records::{
        Document, DocumentOrigin, Given, NewDocument, Owner, Project, Reply, ReplyOwner,
        SharedFrom, SourceKind,
    },
    vault::{AiActivity, AiEvent, Vault, WriteLock, commit::Entry, new_document, not_found},
};
use mdoc_pii::rules::{self, Grant, Number, Refused, Way};
use std::{collections::BTreeSet, ops::Range};

/// The most characters of a delivery's title kept.
const TITLE_CHARS: usize = 120;

/// A delivery, as the connector hands it over once it checked that each
/// document it names was read under the current share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewDelivery {
    /// The documents the app read for it, by id: at least one, each in the
    /// Project now.
    pub read: Vec<String>,
    /// As the app gave it, aliases and all; `None` or blank: "Reply to"
    /// the first document read.
    pub title: Option<String>,
    pub grant: Grant,
    /// As received: aliases, never restored text.
    pub markdown: String,
    /// Land as a new Document too, promoted from the reply.
    pub as_document: bool,
}

/// What a delivery saved: ids and counts, nothing restored.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivered {
    /// The AI Reply it was saved as.
    pub reply: String,
    /// The Document it landed as, when it asked for one.
    pub document: Option<String>,
    /// Values the reply restores now: each identity once, however often
    /// it is named, as the Reply page counts (#1314).
    pub restored: usize,
    /// The alias-shaped tokens in its text that no identity answers, each
    /// once, in order: the app's own text, never a name.
    pub unresolved: Vec<String>,
    /// Its line in the Project's AI activity.
    pub activity: AiActivity,
}

/// A Document as a list of connected apps shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offered {
    pub id: String,
    /// Among those that connected apps may know of, from 1.
    pub place: usize,
    pub chars: usize,
    pub words: usize,
    /// The parts asked for, or why nothing of it may leave.
    pub left: Result<Vec<String>, Refused>,
}

/// What a connected app gets of a Document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Handed {
    pub texts: Vec<String>,
    /// Those in `texts`.
    pub aliases: Vec<String>,
    pub activity: AiActivity,
}

impl Vault {
    /// Saves an answer to text shared from `from`. One to a Document in a
    /// Project is the Project's; one to an Unfiled Document is that
    /// Document's, and goes with it. Only the reply's file is written.
    pub fn receive_reply(
        &self,
        from: &SharedFrom,
        title: String,
        source_app: Option<String>,
        markdown: &str,
    ) -> Result<(Reply, Known), VaultError> {
        let lock = self.write_lock()?;
        let (owner, answer, known) = self.answer_locked(from, markdown, true)?;
        let mut reply = new_reply(owner, title, source_app, answer)?;
        self.write_reply(&lock, &mut reply)?;
        Ok((reply, known))
    }

    /// An answer as [`Self::receive_reply`] would save it, not saved.
    pub fn read_answer(
        &self,
        from: &SharedFrom,
        markdown: &str,
    ) -> Result<(rules::Reply, Known), VaultError> {
        let _lock = self.held_lock()?;
        let (_, answer, known) = self.answer_locked(from, markdown, true)?;
        Ok((answer, known))
    }

    /// `sure`: with [`Self::known_with_all_copies`], not only to see whose it is.
    fn answer_locked(
        &self,
        from: &SharedFrom,
        markdown: &str,
        sure: bool,
    ) -> Result<(ReplyOwner, rules::Reply, Known), VaultError> {
        let (owner, answers) = match from {
            SharedFrom::Project(id) => (ReplyOwner::Project(id.clone()), None),
            SharedFrom::Document(id) => {
                let project = self.load_record::<Document>(id)?.project;
                let owner = match project {
                    Some(project) => ReplyOwner::Project(project),
                    None => ReplyOwner::Document(id.clone()),
                };
                (owner, Some(id.clone()))
            }
        };
        let names = self.reads(&owner)?;
        let mut known = match sure {
            true => self.known_with_all_copies(&names)?,
            false => self.known_locked(&names)?,
        };
        let answer = known.project().receive(markdown, answers);
        Ok((owner, answer, known))
    }

    /// The Projects and Unfiled Documents that can say the most of the names in
    /// `markdown`: more than one is for the user to choose from. None where no
    /// text that left can say any.
    pub fn answered(&self, markdown: &str) -> Result<Vec<SharedFrom>, VaultError> {
        let _lock = self.held_lock()?;
        self.rescan()?;
        let projects = self.projects().into_iter();
        let unfiled = self.documents_in(None).into_iter();
        let places = (projects.map(|project| SharedFrom::Project(project.id)))
            .chain(unfiled.map(|document| SharedFrom::Document(document.id)));
        let (mut most, mut best) = (1, Vec::new());
        for place in places {
            let (answer, mut known) = match self.answer_locked(&place, markdown, false) {
                Ok((_, answer, known)) => (answer, known),
                Err(VaultError::Io(error)) => return Err(VaultError::Io(error)),
                Err(_) => continue,
            };
            let names = known.project();
            let said: BTreeSet<Number> = (names.voices(&answer).iter())
                .map(|voice| names.names.root(voice.number))
                .collect();
            if said.len() > most {
                (most, best) = (said.len(), Vec::new());
            }
            if said.len() == most {
                best.push(place);
            }
        }
        Ok(best)
    }

    /// Whose names a reply of `owner` reads now.
    fn reads(&self, owner: &ReplyOwner) -> Result<Owner, VaultError> {
        Ok(match owner {
            ReplyOwner::Project(id) => Owner::Project(id.clone()),
            ReplyOwner::Document(id) => match self.load_record::<Document>(id) {
                Ok(document) => super::owner_of(&document),
                Err(error) => {
                    let state = self.state();
                    let last = state.manifest.documents.last(id).ok_or(error)?;
                    let project = last.project.clone();
                    project.map_or_else(|| Owner::Document(id.clone()), Owner::Project)
                }
            },
        })
    }

    /// Reply `id` and the names it reads, as of one moment.
    pub fn open_reply(&self, id: &str) -> Result<(Reply, Known), VaultError> {
        let _lock = self.held_lock()?;
        self.open_reply_locked(id)
    }

    fn open_reply_locked(&self, id: &str) -> Result<(Reply, Known), VaultError> {
        let reply: Reply = self.load_record(id)?;
        let mut known = self.known_with_all_copies(&self.reads(&reply.owner)?)?;
        if let Some(read) = &reply.read {
            only_given(&mut known, read);
        }
        Ok((reply, known))
    }

    /// Changes the text or the names of reply `id` by `action`, and its title.
    /// Nothing is written where `action` refuses the stored one.
    pub fn act_on_reply(
        &self,
        id: &str,
        title: Option<String>,
        action: impl FnOnce(&rules::Project<'_>, &mut rules::Reply) -> Result<(), VaultError>,
    ) -> Result<(Reply, Known), VaultError> {
        let lock = self.write_lock()?;
        let (mut reply, mut known) = self.open_reply_locked(id)?;
        let mut answer = reply.open();
        action(&known.project(), &mut answer)?;
        if let Some(title) = title {
            reply.title = title;
            reply.title_names.clear();
        } else if reply.read.is_some() {
            // Only a connected app gives one with aliases.
            let mut title = reply.open_title();
            known.project().tell_title(&mut title, &answer);
            reply.title_names = title.state.names;
        }
        reply.close(answer);
        self.write_reply(&lock, &mut reply)?;
        Ok((reply, known))
    }

    /// The name Document `id` leaves under with its text (a shared file's name, a share sheet's subject and preview
    /// title): "Document 3 – 2026-11-25", nothing of its stored title,
    /// which may hold a name nobody reviewed (#1205). The number is its
    /// place among the Vault's Documents by creation, oldest first, so a
    /// rename, edit or move keeps it and only deleting an older Document
    /// changes it. Creation is stored in whole seconds, so Documents made in
    /// one second sort by id: a newer one may take an older one's number
    /// within that second, never after. The date is the day it was
    /// created, in UTC. Whether the Document may leave is
    /// [`Self::let_out`]'s to decide.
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

    /// Promote to Document: reply `id` with the real words, where the reply
    /// is, for a scan to find its names again. The reply stays.
    pub fn promote_answer(&self, id: &str) -> Result<Document, VaultError> {
        let lock = self.write_lock()?;
        let (reply, mut known) = self.open_reply_locked(id)?;
        let (mut document, mut entries) = self.promoting(&reply, &mut known)?;
        entries.push(self.document_entry(&mut document)?);
        self.commit(&lock, entries)?;
        Ok(document)
    }

    /// The new Document, not written, and the write of its own names.
    fn promoting(
        &self,
        reply: &Reply,
        known: &mut Known,
    ) -> Result<(Document, Vec<Entry>), VaultError> {
        let (markdown, names) = known.project().promoted(&reply.open());
        let title = known.project().shown(&reply.open_title());
        let project = match &known.owner {
            Owner::Project(id) => Some(id.clone()),
            Owner::Document(_) => None,
        };
        let unfiled = project.is_none();
        let new = NewDocument {
            project,
            title,
            source_kind: SourceKind::Markdown,
            origin: DocumentOrigin::Ordinary,
            markdown,
        };
        let mut document = new_document(new_id()?, new, None);
        document.from_reply = Some(reply.id.clone());
        let mut entries = Vec::new();
        if unfiled {
            let mut own = self.empty(Owner::Document(document.id.clone()))?;
            own.file.names = names;
            entries = self.names_entry(&mut own, &NamesFile::default())?;
        }
        Ok((document, entries))
    }

    /// The Documents of `project` that connected apps may know of, by their
    /// ids, the oldest first.
    pub fn for_apps(&self, project: &str) -> Vec<String> {
        let mut documents = self.documents_in(Some(project));
        documents.retain(|document| !document.exclude_from_ai);
        documents.sort_by(|a, b| (a.created, &a.id).cmp(&(b.created, &b.id)));
        documents.into_iter().map(|document| document.id).collect()
    }

    /// Of each of those that opens, the parts that `pick` picks. `leaves`: the
    /// way they go; none for one that only the user sees.
    pub fn list_for_apps(
        &self,
        project: &str,
        leaves: impl Fn(&str) -> Option<Way>,
        pick: impl Fn(&str) -> Vec<Range<usize>>,
    ) -> Result<Vec<Offered>, VaultError> {
        let lock = self.write_lock()?;
        let mut known = self.known_locked(&Owner::Project(project.to_owned()))?;
        known.has_names()?;
        let rules = known.project();
        let (mut listed, mut copies, mut counted) = (Vec::new(), Vec::new(), Vec::new());
        for (at, id) in self.for_apps(project).into_iter().enumerate() {
            let stored: Document = match self.load_record(&id) {
                Err(VaultError::Damaged { .. }) => continue,
                stored => stored?,
            };
            let way = leaves(&id);
            let noted = way.is_some();
            let parts = |text: &str| Ok::<_, VaultError>(pick(text));
            let way = way.unwrap_or(Way::Label);
            let (document, left) = leaving(&rules, &stored, way, parts)?;
            counted.extend(self.recount(&stored, &rules, &document, left.as_ref().err())?);
            let left = left.map(|(texts, copy)| {
                if noted {
                    copies.push(copy);
                }
                texts
            });
            listed.push(Offered {
                id,
                place: at + 1,
                chars: document.state.text.chars().count(),
                words: document.state.text.split_whitespace().count(),
                left,
            });
        }
        let mut entries = self.copying(known, copies)?;
        entries.extend(counted);
        self.commit_some(&lock, entries)?;
        Ok(listed)
    }

    /// Of Document `document` of `project`, the parts that `pick` picks, for
    /// the connected app of `grant`, with a line in the Project's activity.
    /// `part`: the number that the app gave of the part it reads.
    pub fn hand_to_app<E: From<VaultError>>(
        &self,
        project: &str,
        grant: &Grant,
        document: &str,
        part: Option<usize>,
        pick: impl FnOnce(&str) -> Result<Vec<Range<usize>>, E>,
    ) -> Result<Handed, E> {
        let lock = self.write_lock()?;
        let stored: Document = self.load_record(document)?;
        if stored.project.as_deref() != Some(project) {
            return Err(not_found::<Document>(document).into());
        }
        let way = Way::Connector(grant.clone());
        let (texts, copy, mut entries) = self.letting_out(&lock, &stored, way, pick)?;
        let event = AiEvent::Read {
            document: document.to_owned(),
            part,
        };
        let line = AiActivity {
            at: now(),
            app: grant.app.clone(),
            event,
        };
        entries.push(self.activity_entry(project, &line)?);
        self.commit(&lock, entries)?;
        let replaced = copy.aliases.iter().filter(|sent| !sent.stood.is_empty());
        let aliases = replaced.map(|sent| format!("{}_{}", sent.label, sent.number));
        Ok(Handed {
            texts,
            aliases: aliases.collect(),
            activity: line,
        })
    }

    fn activity_entry(&self, project: &str, line: &AiActivity) -> Result<Entry, VaultError> {
        put(
            ObjectKind::Activity,
            project,
            &self.activity_with(project, line)?,
        )
    }

    /// Saves a connected app's `delivery` in `project`: a reply, a Document
    /// made of it where the app asks for one, and a line in the activity, in
    /// one commit. An alias in it reads only whom that app got under it in
    /// the Documents that the delivery names, under the same grant.
    pub fn deliver(&self, project: &str, delivery: NewDelivery) -> Result<Delivered, VaultError> {
        let lock = self.write_lock()?;
        self.deliver_locked(&lock, project, delivery)
    }

    fn deliver_locked(
        &self,
        lock: &WriteLock<'_>,
        project: &str,
        delivery: NewDelivery,
    ) -> Result<Delivered, VaultError> {
        self.load_record::<Project>(project)?;
        let mut titles = Vec::with_capacity(delivery.read.len());
        for id in &delivery.read {
            let document: Document = self.load_record(id)?;
            if document.project.as_deref() != Some(project) {
                return Err(not_found::<Document>(id));
            }
            if document.exclude_from_ai {
                return Err(VaultError::ExcludedFromAi);
            }
            titles.push(document.title);
        }
        let app = delivery.grant.app.clone();
        let read = Given {
            grant: delivery.grant,
            documents: delivery.read,
        };
        let mut known = self.known_with_all_copies(&Owner::Project(project.to_owned()))?;
        only_given(&mut known, &read);
        let answers = match &read.documents[..] {
            [one] => Some(one.clone()),
            _ => None,
        };
        let names = known.project();
        let given = (delivery.title.as_deref())
            .and_then(|title| title.lines().map(str::trim).find(|line| !line.is_empty()));
        let mut title = names.receive(given.unwrap_or_default(), answers.clone());
        cut(&mut title.state);
        if title.state.text.is_empty() {
            title.state.text = reply_to(&titles);
        }
        let answer = names.receive(&delivery.markdown, answers);
        let restored: BTreeSet<Number> = (names.voices(&answer).iter())
            .map(|voice| names.names.root(voice.number))
            .collect();
        let mut seen = BTreeSet::new();
        let unresolved: Vec<String> = (names.unread(&answer).into_iter())
            .map(|range| &answer.state.text[range])
            .filter(|alias| seen.insert(*alias))
            .map(str::to_owned)
            .collect();
        let owner = ReplyOwner::Project(project.to_owned());
        let source_app = (!app.is_empty()).then(|| app.clone());
        let mut reply = new_reply(owner, title.state.text, source_app, answer)?;
        reply.title_names = title.state.names;
        reply.read = Some(read.clone());
        let mut entries = vec![self.reply_entry(&mut reply)?];
        let mut document = None;
        if delivery.as_document {
            let (mut made, own) = self.promoting(&reply, &mut known)?;
            entries.extend(own);
            entries.push(self.document_entry(&mut made)?);
            document = Some(made.id);
        }
        let activity = AiActivity {
            at: reply.created,
            app,
            event: AiEvent::Delivered {
                reply: reply.id.clone(),
                document: document.clone(),
                read: read.documents,
            },
        };
        entries.push(self.activity_entry(project, &activity)?);
        self.commit(lock, entries)?;
        Ok(Delivered {
            reply: reply.id,
            document,
            restored: restored.len(),
            unresolved,
            activity,
        })
    }
}

/// Of the copies, those that the connected app got of the Documents it names.
fn only_given(known: &mut Known, read: &Given) {
    known.copies.retain(|copy| {
        matches!(&copy.way, Way::Connector(to) if *to == read.grant)
            && (copy.document.as_ref()).is_some_and(|id| read.documents.contains(id))
    });
}

/// A title of at most [`TITLE_CHARS`], that ends in no part of an alias or a
/// number.
fn cut(title: &mut rules::ReplyState) {
    let end = (title.text.char_indices().nth(TITLE_CHARS)).map_or(title.text.len(), |(at, _)| at);
    let within = title.names.iter().find(|read| read.at.end > end);
    let mut end = within.map_or(end, |read| read.at.start.min(end));
    let digit = |c: char| c.is_ascii_digit();
    if title.text[end..].starts_with(digit) {
        end = title.text[..end].trim_end_matches(digit).len();
    }
    title.text.truncate(end);
    title.names.retain(|read| read.at.end <= end);
}

fn new_reply(
    owner: ReplyOwner,
    title: String,
    source_app: Option<String>,
    answer: rules::Reply,
) -> Result<Reply, VaultError> {
    let mut reply = Reply {
        id: new_id()?,
        owner,
        title,
        source_app,
        markdown: String::new(),
        created: now(),
        answers: None,
        names: Vec::new(),
        title_names: Vec::new(),
        read: None,
        version: Default::default(),
    };
    reply.close(answer);
    Ok(reply)
}

/// "Reply to Lease.pdf", or "Reply to Lease.pdf and 2 more".
fn reply_to(titles: &[String]) -> String {
    match titles {
        [] => "Reply".to_owned(),
        [one] => format!("Reply to {one}"),
        [first, rest @ ..] => format!("Reply to {first} and {} more", rest.len()),
    }
}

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
