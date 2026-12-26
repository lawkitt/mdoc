//! The AI connector's service over the Vault (ADR 0126). A plain interface,
//! no socket and no MCP: mdoc's listener answers the `mdoc-mcp` shim through
//! [`serve`], which only calls it.
//!
//! - It serves one **AI project**, none until mdoc shares one, and kept in
//!   memory only: every start begins with nothing shared. Unfiled has no
//!   id, so it can never be shared.
//! - [`Connector::list_documents`] lists the AI project's documents that
//!   are not excluded from AI, by AI label, size and state;
//!   [`Connector::get_document`] returns a Ready document's text for AI, or
//!   that it needs review, and above [`LONG`] characters an outline and
//!   numbered parts.
//! - All text leaves by the Vault's one way out, which checks and records it
//!   in the same moment: nothing is cached, and no read reaches another
//!   Project or Unfiled.
//! - Labels never read a stored title: titles come from file names and are
//!   never reviewed; `label.rs` says how they are made.
//! - [`Connector::deliver`] takes an app's answer back: an AI Reply of the
//!   AI project, or a new Document promoted from one, naming documents read
//!   under the current share; it restores only inside mdoc and answers with
//!   ids and counts.
//! - Every read that hands text out, and every delivery, is a line of the
//!   Project's AI activity, with its app and time; a read whose line can't be
//!   written hands nothing out.
//!
//! It exists only while Settings' "AI connector (preview)" is on
//! ([`Connector::start`]).
#![forbid(unsafe_code)]

mod label;
mod parts;
pub mod serve;

pub use mdoc_pii::rules::Refused;
pub use mdoc_vault::{AiActivity, AiEvent, Delivered};
pub use parts::{Heading, LONG, MAX_OUTLINE_HEADINGS, PART_MAX, PartInfo};

use mdoc_pii::{
    handoff::note_for,
    rules::{Grant, Way},
};
use mdoc_store::settings::AiConnectorConfig;
use mdoc_vault::{Handed, NewDelivery, ObjectKind, Vault, VaultError};
use std::{
    collections::HashSet,
    ops::Range,
    sync::{Arc, Mutex, MutexGuard},
};

/// The service: the Vault and the AI project.
pub struct Connector {
    vault: Arc<Vault>,
    share: Mutex<Share>,
}

/// A document of the AI project, as `list_documents` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub doc_id: String,
    /// Its AI label (`label.rs`).
    pub label: String,
    pub size: Size,
    pub state: State,
}

/// A document's length: its Markdown, without the note.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Size {
    /// Unicode characters, as the hosts count their limits.
    pub chars: usize,
    pub words: usize,
}

impl Size {
    fn of(text: &str) -> Self {
        Self {
            chars: text.chars().count(),
            words: text.split_whitespace().count(),
        }
    }
}

/// Whether a document may be read now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ready,
    /// Not Ready now, and why; mdoc asks the user to review it.
    NeedsReview(Refused),
}

/// What `get_document` returns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Read {
    /// A Ready document of at most [`LONG`] characters: its text for AI.
    Text { doc_id: String, text: String },
    /// A Ready document above [`LONG`] characters: the note before its
    /// text, its size, and its parts; the model reads the parts it needs.
    Outline {
        doc_id: String,
        note: String,
        size: Size,
        parts: Vec<PartInfo>,
    },
    /// Part `part` of `of` of a long Ready document, the note before it.
    Part {
        doc_id: String,
        part: usize,
        of: usize,
        text: String,
    },
    /// Not Ready now: no text.
    NeedsReview {
        doc_id: String,
        label: String,
        why: Refused,
    },
}

/// What a read hands out.
enum Shape {
    Text,
    Outline(Size, Vec<parts::Part>),
    Part { of: usize },
}

/// An AI app's answer, delivered: pseudonymized Markdown and
/// the documents it read for it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Delivery {
    pub kind: DeliveryKind,
    /// The reply's title, aliases and all; optional for a reply ("Reply
    /// to" the first document read), needed for a Document.
    pub title: Option<String>,
    /// The documents it read, by id: at least one, each read under the
    /// current share.
    pub read: Vec<String>,
    /// As the app wrote it: aliases, never real names.
    pub markdown: String,
}

/// Where a delivery lands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeliveryKind {
    /// An AI Reply of the AI project, for the Reply page.
    Reply,
    /// A new Document in the AI project, restored and not yet reviewed,
    /// promoted from the AI Reply it is saved as too (`from_reply`).
    Document,
}

#[derive(Debug, thiserror::Error)]
pub enum ConnectorError {
    /// No AI project: mdoc asks to share one.
    #[error("No Project is shared with AI apps.")]
    NothingShared,
    /// No such document in the AI project: another Project's, Unfiled,
    /// deleted or excluded from AI, all alike, so a read learns nothing of
    /// documents outside the share.
    #[error("No such document in the shared Project.")]
    NotShared,
    /// There is no such part: the document has `of`.
    #[error("The document has {of} parts.")]
    NoSuchPart { of: usize },
    /// Another Project was shared while the read ran; nothing read is handed
    /// out.
    #[error("The shared Project changed; ask again.")]
    ShareChanged,
    /// A delivery that names no document, or one not read since the
    /// Project was shared: a reply after a switch (ADR 0126).
    #[error("A delivery names the documents read for it, from the shared Project.")]
    NotRead,
    /// A delivery as a Document without a title.
    #[error("A document needs a title.")]
    TitleNeeded,
    /// A delivery with no text.
    #[error("The delivery has no text.")]
    Empty,
    #[error(transparent)]
    Vault(#[from] VaultError),
}

/// The AI project, and what was read from it since it was shared.
#[derive(Default)]
struct Share {
    now: Option<Shared>,
    /// The documents whose text was handed out under this share, with
    /// the app each was handed to: an app's delivery names only its own.
    served: HashSet<(Grant, String)>,
}

#[derive(Clone, PartialEq, Eq)]
struct Shared {
    project: String,
    /// Another one each time the user shares, so nothing read is handed out
    /// once they stopped.
    id: String,
}

impl Share {
    /// Nothing is served yet.
    fn set(&mut self, now: Option<Shared>) {
        self.now = now;
        self.served.clear();
    }
}

/// Whether `token` has a generated alias's look (`PERSON_1`, `PERSON-1`),
/// whatever names there are.
fn looks_generated(token: &str) -> bool {
    let plain = |b: u8| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_' || b == b'-';
    token.bytes().all(plain) && mdoc_pii::wordings::generated_alias(token).is_some()
}

impl Connector {
    /// The service, while "AI connector (preview)" is on; `None` while it
    /// is off, so nothing of the connector exists. Nothing is shared yet.
    pub fn start(vault: Arc<Vault>, setting: &AiConnectorConfig) -> Option<Self> {
        setting.preview.then(|| Self {
            vault,
            share: Mutex::default(),
        })
    }

    /// The AI project's id; `None`: nothing is shared.
    pub fn ai_project(&self) -> Option<String> {
        self.share_slot()
            .now
            .as_ref()
            .map(|now| now.project.clone())
    }

    /// Share Project `project` with AI apps, in place of any other. It must
    /// open in the Vault.
    pub fn share(&self, project: &str) -> Result<(), ConnectorError> {
        let shared = Shared {
            project: self.vault.project(project)?.id,
            id: Vault::new_share()?,
        };
        self.share_slot().set(Some(shared));
        Ok(())
    }

    /// Share nothing.
    pub fn stop_sharing(&self) {
        self.share_slot().set(None);
    }

    /// `list_documents` for AI app `app`: the AI project's documents not
    /// excluded from AI, oldest first, each checked now.
    pub fn list_documents(&self, app: &str) -> Result<Vec<Listed>, ConnectorError> {
        self.list(|shared, _| Some(Way::Connector(Grant::new(&shared.id, app))))
    }

    /// The same list, for the user to see: nothing leaves.
    pub fn listed(&self) -> Result<Vec<Listed>, ConnectorError> {
        self.list(|_, _| None)
    }

    /// The label of document `doc_id`, for a link that opens an AI app; none
    /// where it is not listed.
    pub fn label(&self, doc_id: &str) -> Result<Option<String>, ConnectorError> {
        let listed = self.list(|_, id| (id == doc_id).then_some(Way::Label))?;
        let own = listed.into_iter().find(|row| row.doc_id == doc_id);
        Ok(own.map(|row| row.label))
    }

    fn list(
        &self,
        leaves: impl Fn(&Shared, &str) -> Option<Way>,
    ) -> Result<Vec<Listed>, ConnectorError> {
        let shared = self.shared()?;
        let leaves = |id: &str| leaves(&shared, id);
        let heading = |text: &str| label::heading(text).into_iter().collect();
        let offered = self.vault.list_for_apps(&shared.project, leaves, heading);
        self.still(&shared, None)?;
        let mut labels = label::Labels::default();
        let listed = offered?.into_iter().map(|one| {
            let heading = (one.left.as_ref().ok()).and_then(|texts| texts.first().cloned());
            Listed {
                doc_id: one.id,
                label: labels.next(one.place, heading),
                size: Size {
                    chars: one.chars,
                    words: one.words,
                },
                state: match one.left {
                    Ok(_) => State::Ready,
                    Err(why) => State::NeedsReview(why),
                },
            }
        });
        Ok(listed.collect())
    }

    /// `get_document` for AI app `app`: document `doc_id` of the AI
    /// project, checked now. `part`: `None` for its text, or its outline
    /// above [`LONG`] characters; `Some(n)` for part n, from 1. A short
    /// document has one part, its text.
    pub fn get_document(
        &self,
        app: &str,
        doc_id: &str,
        part: Option<usize>,
    ) -> Result<Read, ConnectorError> {
        let shared = self.shared()?;
        let grant = Grant::new(&shared.id, app);
        let project = &shared.project;
        let mut shape = Shape::Text;
        let handed = (self.vault).hand_to_app(project, &grant, doc_id, part, |text| {
            let (picked, ranges) = pick(text, part)?;
            shape = picked;
            Ok(ranges)
        });
        let served = handed.is_ok().then(|| (grant, doc_id.to_owned()));
        self.still(&shared, served)?;
        match handed {
            Ok(handed) => Ok(read(doc_id.to_owned(), part, shape, handed)),
            Err(ConnectorError::Vault(VaultError::Refused(why))) => {
                let at = (self.vault.for_apps(project).iter()).position(|id| id == doc_id);
                Ok(Read::NeedsReview {
                    doc_id: doc_id.to_owned(),
                    label: label::numbered(at.map_or(0, |at| at + 1)),
                    why,
                })
            }
            Err(ConnectorError::Vault(
                VaultError::NotFound { .. } | VaultError::ExcludedFromAi | VaultError::InvalidId,
            )) => Err(ConnectorError::NotShared),
            Err(error) => Err(error),
        }
    }

    /// `deliver_reply` for AI app `app`: `delivery` saved as an AI Reply of
    /// the AI project, each alias read by what `app` was handed of the
    /// documents it names, and as a Document promoted from it for
    /// [`DeliveryKind::Document`] ([`Vault::deliver`]). Refused
    /// unless each document it names was read by `app` since the Project was
    /// shared ([`ConnectorError::NotRead`]) and is still in it
    /// ([`ConnectorError::NotShared`]). The answer holds ids and counts, and
    /// the aliases no identity answers that look like generated ones:
    /// nothing restored, and no word told to be a custom alias of the
    /// Project.
    pub fn deliver(&self, app: &str, delivery: Delivery) -> Result<Delivered, ConnectorError> {
        let Delivery {
            kind,
            title,
            read,
            markdown,
        } = delivery;
        if markdown.trim().is_empty() {
            return Err(ConnectorError::Empty);
        }
        let blank = (title.as_deref()).is_none_or(|title| title.trim().is_empty());
        if kind == DeliveryKind::Document && blank {
            return Err(ConnectorError::TitleNeeded);
        }
        let (mut named, mut seen) = (read, HashSet::new());
        named.retain(|id| seen.insert(id.clone()));
        // Held to the end: the share can't change while the reply is saved.
        let mut share = self.share_slot();
        let Some(Shared { project, id }) = share.now.clone() else {
            return Err(ConnectorError::NothingShared);
        };
        if let Err(VaultError::NotFound { .. }) = self.vault.project(&project) {
            share.set(None);
            return Err(ConnectorError::NothingShared);
        }
        let grant = Grant::new(&id, app);
        let read_by_app = |id: &String| share.served.contains(&(grant.clone(), id.clone()));
        if named.is_empty() || !named.iter().all(read_by_app) {
            return Err(ConnectorError::NotRead);
        }
        let new = NewDelivery {
            read: named,
            title,
            grant,
            markdown,
            as_document: kind == DeliveryKind::Document,
        };
        match self.vault.deliver(&project, new) {
            Ok(mut delivered) => {
                // Any other spelling ("BUYER", "person 2") is a token only
                // because the Project has that alias.
                delivered.unresolved.retain(|token| looks_generated(token));
                Ok(delivered)
            }
            Err(VaultError::NotFound {
                kind: ObjectKind::Project,
                ..
            }) => {
                share.set(None);
                Err(ConnectorError::NothingShared)
            }
            Err(VaultError::NotFound { .. } | VaultError::ExcludedFromAi) => {
                Err(ConnectorError::NotShared)
            }
            Err(error) => Err(error.into()),
        }
    }

    fn share_slot(&self) -> MutexGuard<'_, Share> {
        self.share.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// The AI project, if it still opens. A deleted Project is shared no more.
    fn shared(&self) -> Result<Shared, ConnectorError> {
        let now = self.share_slot().now.clone();
        let shared = now.ok_or(ConnectorError::NothingShared)?;
        match self.vault.project(&shared.project) {
            Ok(_) => Ok(shared),
            Err(VaultError::NotFound { .. }) => {
                let mut share = self.share_slot();
                if share.now == Some(shared) {
                    share.set(None);
                }
                Err(ConnectorError::NothingShared)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// Whether what was read under `shared` may still be handed out; `served`
    /// is noted in the same moment.
    fn still(
        &self,
        shared: &Shared,
        served: Option<(Grant, String)>,
    ) -> Result<(), ConnectorError> {
        #[cfg(test)]
        tests::after_read(self);
        let mut share = self.share_slot();
        match &share.now {
            Some(now) if now == shared => {
                share.served.extend(served);
                Ok(())
            }
            Some(_) => Err(ConnectorError::ShareChanged),
            None => Err(ConnectorError::NothingShared),
        }
    }
}

/// What a read of `text`, or of `part` of it, hands out.
fn pick(text: &str, part: Option<usize>) -> Result<(Shape, Vec<Range<usize>>), ConnectorError> {
    if text.chars().count() <= LONG {
        let whole = 0..text.len();
        return match part {
            None | Some(1) => Ok((Shape::Text, vec![whole])),
            Some(_) => Err(ConnectorError::NoSuchPart { of: 1 }),
        };
    }
    let mut parts = parts::parts(text);
    let of = parts.len();
    let Some(part) = part else {
        let mut left = MAX_OUTLINE_HEADINGS;
        for part in &mut parts {
            part.headings.truncate(left);
            left -= part.headings.len();
        }
        let headings = parts.iter().flat_map(|part| &part.headings);
        let ranges = headings.map(|heading| heading.range.clone()).collect();
        return Ok((Shape::Outline(Size::of(text), parts), ranges));
    };
    let chosen = part.checked_sub(1).and_then(|at| parts.get(at));
    let chosen = chosen.ok_or(ConnectorError::NoSuchPart { of })?;
    Ok((Shape::Part { of }, vec![chosen.range.clone()]))
}

fn read(doc_id: String, part: Option<usize>, shape: Shape, handed: Handed) -> Read {
    let note = note_for(handed.aliases.iter().map(String::as_str));
    let mut texts = handed.texts.into_iter();
    match shape {
        Shape::Text => Read::Text {
            doc_id,
            text: note + &texts.collect::<String>(),
        },
        Shape::Part { of } => Read::Part {
            doc_id,
            part: part.unwrap_or(1),
            of,
            text: note + &texts.collect::<String>(),
        },
        Shape::Outline(size, parts) => {
            let parts = parts.into_iter().zip(1..).map(|(one, part)| PartInfo {
                part,
                chars: one.chars,
                headings: (one.headings.iter().zip(&mut texts))
                    .map(|(heading, text)| Heading {
                        level: heading.level,
                        text,
                    })
                    .collect(),
            });
            Read::Outline {
                doc_id,
                note,
                size,
                parts: parts.collect(),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdoc_vault::{DocumentOrigin, NewDocument, NewProject, SourceKind};
    use std::cell::RefCell;

    const CLAUDE: &str = "Claude";

    /// What the user does while a read is under way.
    type Meanwhile = Box<dyn FnOnce(&Connector)>;

    thread_local! {
        /// Run once after a read, before the share is checked again: what
        /// the user does while a read is under way.
        static MEANWHILE: RefCell<Option<Meanwhile>> = RefCell::new(None);
    }

    pub(super) fn after_read(connector: &Connector) {
        if let Some(meanwhile) = MEANWHILE.with(|slot| slot.borrow_mut().take()) {
            meanwhile(connector);
        }
    }

    fn meanwhile(then: impl FnOnce(&Connector) + 'static) {
        MEANWHILE.with(|slot| *slot.borrow_mut() = Some(Box::new(then)));
    }

    /// A connector sharing a Project with one Ready document, another
    /// Project's id, and the document's id.
    fn shared() -> (tempfile::TempDir, Connector, String, String) {
        let temp = tempfile::tempdir().unwrap();
        let vault = Arc::new(Vault::open(temp.path().join("vault"), &[7; 32]).unwrap());
        let project = |name: &str| {
            let new = NewProject {
                name: name.into(),
                ..NewProject::default()
            };
            vault.create_project(new).unwrap().id
        };
        let (case, other) = (project("Case"), project("Other"));
        let new = NewDocument {
            project: Some(case.clone()),
            title: "Letter".into(),
            source_kind: SourceKind::Text,
            origin: DocumentOrigin::Ordinary,
            markdown: "Signed.".into(),
        };
        let letter = vault.create_document(new).unwrap().id;
        mdoc_vault::test_support::replace_all(&vault, &letter, &[]).unwrap();
        let connector = Connector::start(
            vault,
            &AiConnectorConfig {
                preview: true,
                ..Default::default()
            },
        )
        .unwrap();
        connector.share(&case).unwrap();
        (temp, connector, other, letter)
    }

    /// Stop sharing while a read is under way: what it read is not handed
    /// out.
    #[test]
    fn a_read_under_way_when_sharing_stops_hands_out_nothing() {
        let (_temp, connector, _, letter) = shared();
        assert!(connector.get_document(CLAUDE, &letter, None).is_ok());
        meanwhile(Connector::stop_sharing);
        assert!(matches!(
            connector.get_document(CLAUDE, &letter, None),
            Err(ConnectorError::NothingShared)
        ));
    }

    /// Nor is it under another share.
    #[test]
    fn a_read_under_way_when_the_share_changes_hands_out_nothing() {
        let (_temp, connector, other, letter) = shared();
        meanwhile(move |connector| connector.share(&other).unwrap());
        assert!(matches!(
            connector.get_document(CLAUDE, &letter, None),
            Err(ConnectorError::ShareChanged)
        ));
        assert!(connector.share_slot().served.is_empty());
        // Nor is the same Project shared again the share it was read under.
        let shared = connector.ai_project().unwrap();
        connector.share(&shared).unwrap();
        meanwhile(Connector::stop_sharing);
        assert!(matches!(
            connector.list_documents(CLAUDE),
            Err(ConnectorError::NothingShared)
        ));
    }
}
