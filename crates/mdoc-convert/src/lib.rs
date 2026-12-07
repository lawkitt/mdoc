//! The one-time converter (#1601, docs/specs/names-converter.md): at the
//! first launch of 0.5.0 each owner's documents are admitted, Project by
//! Project, into the owner's table with the move's function (#1527,
//! Decision 40). It goes in the version after 0.5.0 (#1603).
//!
//! This part reads the old formats, admits names and writes each
//! document's review in format 3, checked to restore; it stores nothing.
//! `convert` over a Vault waits for #1595's `convert_owner`.
#![forbid(unsafe_code)]

mod door;
mod old;
mod reply;
mod review;
mod table;
mod write;

pub use reply::ReplyNames;
pub use review::Admitted;

use mdoc_pii::{
    names::{NameError, NameId},
    saved::v3,
};
use mdoc_vault::{NamesTable, names::admit};
use serde::Deserialize;
use std::fmt;

/// One owner's records as stored, of whatever shape: what
/// `mdoc_vault::OwnerRecords` will hand the converter (#1595 part c).
#[derive(Clone, Debug, Default)]
pub struct OwnerJson {
    /// `None` when none is stored; one stored with no names (only
    /// `given`) is kept as it is.
    pub table: Option<NamesTable>,
    /// The Project's record; `None` for an Unfiled Document's owner.
    pub project: Option<Vec<u8>>,
    /// Each document's record; `None`: it does not open.
    pub documents: Vec<(String, Option<Vec<u8>>)>,
    pub replies: Vec<(String, Option<Vec<u8>>)>,
}

/// A document's record as read: `None` when converted before.
type Record = Result<Option<old::Document>, Reason>;

/// What admitting an owner's names gave.
#[derive(Clone, Debug, Default)]
pub struct OwnerNames {
    /// Its table, every admitted document's names in.
    pub table: NamesTable,
    /// Each document converted, oldest first.
    pub documents: Vec<(String, Converted)>,
    /// The documents whose review is format 3 already: converted before,
    /// left as they are.
    pub current: Vec<String>,
    pub failed: Vec<Failed>,
    pub replies: Vec<ReplyNames>,
    /// The replies not read: whose record does not open, or whose Unfiled
    /// owner's mapping does not.
    pub unread_replies: Vec<String>,
    /// The Project's dismissed hints, as pairs of ids.
    pub hints: Vec<(NameId, NameId)>,
}

/// A document as converted: what its record holds after.
#[derive(Clone, Debug)]
pub struct Converted {
    /// Its text, each replaced occurrence showing its name's alias.
    pub markdown: String,
    /// Its review, by name in its owner's table.
    pub review: v3::SavedReview,
    /// What admitting its review gave; `None` when it had none.
    pub admitted: Option<Admitted>,
}

/// A document that cannot be converted: left as stored and named to the
/// user with its reason (Decision 70).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failed {
    pub document: String,
    pub title: String,
    pub reason: Reason,
}

/// Why a document cannot be converted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Its record does not open.
    DoesNotOpen,
    /// Its Project's record does not open.
    ProjectDoesNotOpen,
    /// Its saved review is of a format newer than the old ones.
    Newer(u32),
    /// Its saved review does not fit its text.
    DoesNotFit,
    /// Its v0.4.0 review names one of several who held an alias, and its
    /// wordings do not tell which (Decision 80).
    AliasHeldTwice(String),
    /// Its owner's names have a category this version does not know.
    UnknownCategory(String),
    /// Its names cannot be admitted into its owner's table.
    Names(NameError),
    /// A replaced name in it names no name its owner's table holds.
    Unnamed,
    /// Its text holds a forgotten name's own alias, or, with no review, a
    /// name's own alias, which cannot be told from words of the text.
    CustomAlias(String),
    /// Its text holds the alias of a name that has no wording.
    NoSlot(String),
    /// Its review as written does not restore over its text.
    DoesNotRestore,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DoesNotOpen => f.write_str("Its record could not be read."),
            Self::ProjectDoesNotOpen => f.write_str("Its Project's record could not be read."),
            Self::Newer(_) => f.write_str("Its review was saved by a newer mdoc."),
            Self::DoesNotFit => f.write_str("Its saved review does not match its text."),
            Self::AliasHeldTwice(alias) => {
                write!(f, "Its {alias} was held by more than one name.")
            }
            Self::UnknownCategory(token) => {
                write!(f, "Its names include an unknown kind, {token}.")
            }
            Self::Names(error) => write!(f, "Its names could not be added: {error}."),
            Self::Unnamed => f.write_str("A replaced name in it could not be found."),
            Self::CustomAlias(alias) => {
                write!(f, "Its {alias} could not be told from its own words.")
            }
            Self::NoSlot(alias) => write!(f, "Its {alias} names nothing to restore."),
            Self::DoesNotRestore => f.write_str("Its converted review did not restore."),
        }
    }
}

/// Converts `owner`'s documents, oldest first, into its table: the table
/// starts as the owner's old mapping when none is stored, and each
/// document's saved review is read in format 1 or 2, admitted with
/// [`admit`], written in format 3 and restored once. A document that fails
/// leaves the table as it was. `new_id` gives a fresh name id.
pub fn admit_owner(
    owner: &OwnerJson,
    new_id: &mut dyn FnMut() -> Result<NameId, NameError>,
) -> OwnerNames {
    let mut answer = OwnerNames {
        table: owner.table.clone().unwrap_or_default(),
        ..OwnerNames::default()
    };
    let mut documents: Vec<(u64, String, String, Record)> = (owner.documents)
        .iter()
        .map(|(id, bytes)| {
            let value = (bytes.as_deref())
                .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(bytes).ok());
            // Named to the user by its title, else, when none can be read,
            // by its id.
            let title = (value.as_ref())
                .and_then(|value| value.get("title")?.as_str())
                .filter(|title| !title.is_empty())
                .unwrap_or(id)
                .to_string();
            // Oldest first: one with no time read last.
            let created = (value.as_ref())
                .and_then(|value| value.get("created")?.as_u64())
                .unwrap_or(u64::MAX);
            let record = value.ok_or(Reason::DoesNotOpen).and_then(read_document);
            (created, id.clone(), title, record)
        })
        .collect();
    documents.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
    let documents: Vec<(String, String, Record)> = (documents.into_iter())
        .map(|(_, id, title, record)| (id, title, record))
        .collect();
    let project = match &owner.project {
        Some(bytes) => match serde_json::from_slice::<old::Project>(bytes) {
            Ok(project) => Some(project),
            Err(_) => {
                answer.failed = (documents.into_iter())
                    .map(|(document, title, _)| Failed {
                        document,
                        title,
                        reason: Reason::ProjectDoesNotOpen,
                    })
                    .collect();
                return answer;
            }
        },
        None => None,
    };
    let mapping = match &project {
        Some(project) => Some(project.mapping.clone()),
        // An Unfiled Document's owner: its one document's own names, read
        // apart from its review, so a review that does not open keeps them.
        None => (owner.documents.iter()).find_map(|(_, bytes)| own_mapping(bytes.as_deref())),
    };
    // Its replies wait for a mapping that opens: read against none, each
    // would lose what its tokens meant.
    let replies_wait = mapping.is_none();
    let mapping = mapping.unwrap_or_default();
    let ids = table::Ids::of(&mapping);
    if owner.table.is_none() {
        match table::table_of(&mapping) {
            Ok(table) => answer.table = table,
            Err(reason) => {
                answer.failed = (documents.into_iter())
                    .map(|(document, title, _)| Failed {
                        document,
                        title,
                        reason: reason.clone(),
                    })
                    .collect();
                return answer;
            }
        }
    }
    for (document, title, record) in documents {
        let converted = record.and_then(|record| {
            (record.map(|record| {
                let at = Owner {
                    mapping: &mapping,
                    ids: &ids,
                    table: &answer.table,
                };
                convert_document(&document, record, &at, new_id)
            }))
            .transpose()
        });
        match converted {
            Ok(Some((converted, table))) => {
                answer.table = table;
                answer.documents.push((document, converted));
            }
            Ok(None) => answer.current.push(document),
            Err(reason) => answer.failed.push(Failed {
                document,
                title,
                reason,
            }),
        }
    }
    for (id, bytes) in &owner.replies {
        let read = (bytes.as_deref()).filter(|_| !replies_wait);
        match read.and_then(|bytes| serde_json::from_slice::<old::Reply>(bytes).ok()) {
            Some(reply) => {
                (answer.replies).push(reply::reply_names(&reply, &mapping, &ids, &answer.table))
            }
            None => answer.unread_replies.push(id.clone()),
        }
    }
    if let Some(project) = &project {
        answer.hints = reply::hint_ids(
            &project.dismissed_hints,
            &project.dismissed_hint_ids,
            &mapping,
            &answer.table,
        );
    }
    answer
}

/// What a document is converted against: its owner's old mapping, how its
/// ids read, and its owner's table as the documents before it left it.
struct Owner<'a> {
    mapping: &'a old::Mapping,
    ids: &'a table::Ids,
    table: &'a NamesTable,
}

/// Document `document`, `record`, converted, with the table it leaves: its
/// review, if it has one, admitted into a copy of `owner`'s table and
/// written by name in it, else one read from its tokens; then moved to the
/// aliases its names show as and restored once.
fn convert_document(
    document: &str,
    record: old::Document,
    owner: &Owner<'_>,
    new_id: &mut dyn FnMut() -> Result<NameId, NameError>,
) -> Result<(Converted, NamesTable), Reason> {
    let mut table = owner.table.clone();
    let (review, admitted) = match record.review {
        None => (
            write::unreviewed(&record.markdown, &table, owner.mapping)?,
            None,
        ),
        Some(review) => {
            let review = old_review(document, review, &record.markdown, owner, new_id)?;
            let mut admitted = review::incoming(&review, owner.ids, &table);
            admitted.translation =
                admit(&admitted.incoming, &mut table, None, new_id).map_err(Reason::Names)?;
            let mut written =
                write::written(&review, &record.markdown, &admitted, owner.ids, &table)?;
            write::strays(&mut written, &record.markdown, &table, owner.mapping)?;
            (written, Some(admitted))
        }
    };
    let (review, markdown) = write::moved(review, &record.markdown, &table);
    write::check(&review, &markdown, &table)?;
    let converted = Converted {
        markdown,
        review,
        admitted,
    };
    Ok((converted, table))
}

/// Old review `review` of document `document` as it opens: its keys
/// filled, checked against `markdown`, and the mapping's Not a name notes
/// for it taken off its pending mentions.
fn old_review(
    document: &str,
    mut review: old::SavedReview,
    markdown: &str,
    owner: &Owner<'_>,
    new_id: &mut dyn FnMut() -> Result<NameId, NameError>,
) -> Result<old::SavedReview, Reason> {
    let mapping = owner.mapping;
    if review.format > old::FORMAT {
        return Err(Reason::Newer(review.format));
    }
    if review.lacks_keys() {
        review.fill_keys(
            |alias, wordings| {
                let holder = (mapping.holder(alias, wordings))
                    .map_err(|()| Reason::AliasHeldTwice(alias.to_string()))?;
                Ok(holder.map(|i| (i.id.clone(), i.alias == alias, i.folded.clone())))
            },
            &mut |_| new_id().map_err(Reason::Names),
        )?;
    }
    if !review.fits(markdown) {
        return Err(Reason::DoesNotFit);
    }
    let notes: Vec<(String, String)> = (mapping.not_names.iter())
        .filter(|note| note.document == document)
        .map(|note| (owner.ids.read(&note.identity), note.wording.clone()))
        .collect();
    review.leave_off(&notes, |key| owner.ids.read(key));
    Ok(review)
}

/// An Unfiled Document's own mapping, whatever its review: none stored is
/// an empty one; `None` when its record or its mapping does not open.
fn own_mapping(bytes: Option<&[u8]>) -> Option<old::Mapping> {
    let value = serde_json::from_slice::<serde_json::Value>(bytes?).ok()?;
    match value.get("mapping") {
        Some(mapping) => old::Mapping::deserialize(mapping).ok(),
        None => Some(old::Mapping::default()),
    }
}

/// A document's record of an old shape: its review's format read first,
/// so a review of a newer shape is [`Reason::Newer`], not unreadable.
/// `None` for a review of format 3: converted before.
fn read_document(value: serde_json::Value) -> Record {
    let format = (value.get("review"))
        .and_then(|review| review.get("format")?.as_u64())
        .map(|format| u32::try_from(format).unwrap_or(u32::MAX));
    match format {
        Some(v3::FORMAT) => return Ok(None),
        Some(format) if format > old::FORMAT => return Err(Reason::Newer(format)),
        _ => {}
    }
    serde_json::from_value(value)
        .map(Some)
        .map_err(|_| Reason::DoesNotOpen)
}

#[cfg(test)]
mod tests;
