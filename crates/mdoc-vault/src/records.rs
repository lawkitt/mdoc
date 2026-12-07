//! Project, Document and AI Reply records (#1091 Decision 16), stored as
//! JSON.
//! Later items add their fields with `#[serde(default)]`.
use mdoc_pii::{Category, names::NameId, saved::v3::SavedReview};
use mdoc_store::lists::Lists;
use serde::{Deserialize, Serialize};

/// A Project: a named workspace whose Documents share one names table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Project {
    pub id: String,
    pub name: String,
    /// `None`: the colour [`Colour::for_id`] picks.
    #[serde(default)]
    pub colour: Option<Colour>,
    #[serde(default)]
    pub pinned: bool,
    /// Seconds since the Unix epoch.
    pub created: u64,
    /// Seconds since the Unix epoch of the last change through the Vault.
    pub updated: u64,
    /// Bumped on every change; a handle never writes one older than the
    /// last it wrote.
    pub revision: u64,
    /// Its Always and Never lists, from its Documents' manual marks and
    /// Keeps; they win over the user-wide ones (`Lists::effective`).
    #[serde(default)]
    pub lists: Lists,
    /// Category tokens scans in its Documents skip.
    #[serde(default)]
    pub skip: Vec<String>,
    /// Dismissed merge hints as pairs of name ids (#1527 Decision 82): a
    /// Forget leaves no wording of the name here.
    #[serde(default)]
    pub dismissed_hint_ids: Vec<(NameId, NameId)>,
}

impl Project {
    /// Whether the hint to merge `a` and `b`, either way round, was
    /// dismissed.
    pub fn hint_dismissed(&self, a: &str, b: &str) -> bool {
        (self.dismissed_hint_ids.iter()).any(|(x, y)| (x == a && y == b) || (x == b && y == a))
    }

    /// Dismiss the hint to merge `a` and `b`; `false` when it already was.
    pub fn dismiss_hint(&mut self, a: &str, b: &str) -> bool {
        if self.hint_dismissed(a, b) {
            return false;
        }
        self.dismissed_hint_ids.push((a.to_string(), b.to_string()));
        true
    }

    /// The categories its scans skip.
    pub fn skipped(&self) -> std::collections::HashSet<Category> {
        Category::ALL
            .into_iter()
            .filter(|c| self.skip.iter().any(|s| s == c.token()))
            .collect()
    }
}

/// What a new Project starts with.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct NewProject {
    pub name: String,
    pub colour: Option<Colour>,
    pub pinned: bool,
}

/// A Document: its Markdown and what the Vault keeps beside it. Not `Eq`:
/// its review holds detection scores.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Document {
    pub id: String,
    /// The Project it belongs to; `None`: Unfiled. Changed only by a move,
    /// never by an update or save.
    pub project: Option<String>,
    pub title: String,
    pub source_kind: SourceKind,
    #[serde(default)]
    pub origin: DocumentOrigin,
    /// Never offered to an AI (Copy for AI, the shelf, MCP).
    #[serde(default)]
    pub exclude_from_ai: bool,
    /// Seconds since the Unix epoch.
    pub created: u64,
    /// Seconds since the Unix epoch of the last change through the Vault.
    pub updated: u64,
    /// Bumped on every change; a handle never writes one older than the
    /// last it wrote.
    pub revision: u64,
    /// The revision that last changed its Markdown or review: a writer
    /// that read revision `r` writes them only while this is at most `r`
    /// ([`crate::Vault::update_document_at`], #1732). Its notes, counts,
    /// title and checks never move it.
    #[serde(default)]
    pub content_revision: u64,
    pub markdown: String,
    /// Imported with no text yet: the app converts its Source Original when
    /// it opens. Set only by [`crate::Vault::import_document`] with empty
    /// text; a move keeps it; a save of text clears it (the app clears it
    /// itself for a conversion that made no text), and no later save sets
    /// it again. Read it through [`Document::pending_conversion`].
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub unconverted: bool,
    /// Scanned for names, so a scan that found nothing reopens as scanned.
    #[serde(default)]
    pub scanned: bool,
    /// Below the phones' floor, the user said "I checked the names myself"
    /// of its text as last saved (Vault & Projects item 48): with no scan,
    /// its Ready fingerprint counts only with this. Written by every save
    /// of its text; a move clears it. An older build ignores it, and drops
    /// it when it saves the record: the text then asks again.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub names_checked_by_hand: bool,
    /// The SHA-256, in hex, of the text last saved while Ready
    /// ([`Document::set_ready`]); readiness itself is checked when text
    /// leaves ([`crate::Vault::readiness`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ready_fingerprint: Option<String>,
    /// The review as it stood at the last save (#1091 Decision 16), so a
    /// reopened Document needs no rescan; `None` until it has one. Format
    /// 3: positions and references to its owner's table, no alias or
    /// wording text (#1527 Decision 33). Its ranges are in `markdown` as
    /// saved with it: restore it only over that text and that table
    /// (`mdoc_pii::Review::restore_names`). A move clears it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub review: Option<SavedReview>,
    /// The Source Original kept in `original.enc`; `None` for a pasted or
    /// new document. Set only by [`crate::Vault::import_document`]: a save
    /// or update keeps it as stored.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub original: Option<Original>,
    /// What its review counted at the last save, so lists show it without
    /// opening it; `None` until a save says. A move clears it with the
    /// review.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub counts: Option<ReviewCounts>,
    /// The user's private notes (#1091 Decision 3), as typed; empty: none.
    /// Never part of what leaves for an AI ([`crate::Vault::text_for_ai`]),
    /// nor of its summary: lists and search never read them. Export
    /// Project writes them beside the Markdown.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
    /// The AI Reply it was promoted from ([`crate::Vault::promote_reply`]);
    /// set only there, and kept as stored by every later write. The Reply
    /// may have been deleted since.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub from_reply: Option<String>,
}

impl Document {
    /// Whether its Source Original still waits to be converted: no text,
    /// and imported so ([`Document::unconverted`]) or, for a Document
    /// imported before that flag, never written since (revision 1).
    pub fn pending_conversion(&self) -> bool {
        self.original.is_some()
            && self.markdown.is_empty()
            && (self.unconverted || self.revision == 1)
    }
}

/// What the Document record knows of its Source Original; the sealed file
/// holds the source's bytes only (#1091 Decisions 14 and 16).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Original {
    /// The SHA-256, in lowercase hex, of the source's bytes: a repeated
    /// import of the same file finds this Document (#1091 Decision 7).
    pub sha256: String,
    /// The source's length in bytes.
    pub len: u64,
    #[serde(flatten)]
    pub info: OriginalInfo,
}

/// What the importer tells the Vault about a source beside its bytes.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct OriginalInfo {
    /// The file name it was imported from, without its folder.
    pub file_name: String,
    /// Password-protected: the original stays locked as imported
    /// (#1091 Decision 23).
    #[serde(default)]
    pub password_protected: bool,
    /// The import's warning, as shown when it was imported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub import_warning: Option<String>,
    /// The left-out line: what else the Markdown leaves out, counted.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub left_out: Option<String>,
}

/// A review's mentions by state, as the caller counted them at a save.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReviewCounts {
    /// Proposals left.
    pub proposed: u64,
    pub replaced: u64,
    pub kept: u64,
}

/// What a new Document starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewDocument {
    /// `None`: Unfiled.
    pub project: Option<String>,
    pub title: String,
    pub source_kind: SourceKind,
    pub origin: DocumentOrigin,
    pub markdown: String,
}

/// How a document began in mdoc; the mobile core's `DocumentOrigin`, in
/// its wire form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DocumentOrigin {
    /// Imported, pasted or scanned, or a new document the user renamed.
    #[default]
    Ordinary,
    /// New document: named after its first line until the user renames it.
    New,
    /// Try a sample's document.
    Sample,
}

/// The file family a Document was made from, stored as a lowercase string.
/// The exact format comes from the original's file name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SourceKind {
    Pdf,
    Word,
    Spreadsheet,
    Presentation,
    Ebook,
    Image,
    Scan,
    Markdown,
    /// Plain text, and pasted and new documents; [`DocumentOrigin`] tells
    /// them apart.
    Text,
}

/// The eight Project swatches, in hue order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Colour {
    Red,
    Orange,
    Amber,
    Green,
    Teal,
    Blue,
    Violet,
    Pink,
}

impl Colour {
    pub const ALL: [Self; 8] = [
        Self::Red,
        Self::Orange,
        Self::Amber,
        Self::Green,
        Self::Teal,
        Self::Blue,
        Self::Violet,
        Self::Pink,
    ];

    /// Its hue in degrees (0..360).
    pub fn hue(self) -> u32 {
        match self {
            Self::Red => 0,
            Self::Orange => 30,
            Self::Amber => 45,
            Self::Green => 120,
            Self::Teal => 175,
            Self::Blue => 220,
            Self::Violet => 270,
            Self::Pink => 325,
        }
    }

    /// The swatch nearest a hue taken from the id: a Project's colour until
    /// the user picks one.
    pub fn for_id(id: &str) -> Self {
        let hue = u32::from_str_radix(id.get(..6).unwrap_or(""), 16).unwrap_or(0) % 360;
        Self::ALL
            .into_iter()
            .min_by_key(|colour| {
                let distance = hue.abs_diff(colour.hue());
                distance.min(360 - distance)
            })
            .unwrap_or(Self::Red)
    }
}

/// What the Project tree and search need of a Project, kept in the
/// manifest so listing opens no record.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectSummary {
    pub id: String,
    pub name: String,
    pub colour: Option<Colour>,
    pub pinned: bool,
    pub created: u64,
    pub updated: u64,
}

impl ProjectSummary {
    pub fn of(project: &Project) -> Self {
        Self {
            id: project.id.clone(),
            name: project.name.clone(),
            colour: project.colour,
            pinned: project.pinned,
            created: project.created,
            updated: project.updated,
        }
    }
}

/// What the Project tree and search need of a Document; no text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DocumentSummary {
    pub id: String,
    pub project: Option<String>,
    pub title: String,
    pub source_kind: SourceKind,
    pub origin: DocumentOrigin,
    pub exclude_from_ai: bool,
    pub scanned: bool,
    pub created: u64,
    pub updated: u64,
    /// The original's SHA-256 in hex, for the repeated-import check.
    #[serde(default)]
    pub source_sha256: Option<String>,
    /// [`Document::counts`].
    #[serde(default)]
    pub counts: Option<ReviewCounts>,
    /// The names its saved review refers to (#1527 Decision 34), for
    /// [`crate::Vault::names_in_use`]: the names and seeds of its wordings
    /// with a mention or a pending occurrence, its owns, its replaced
    /// occurrences' and its assignments', each once, sorted. A wording proposed with no mention
    /// here, a Keep, a Not a name and an owner pair use no name.
    #[serde(default)]
    pub names: Vec<NameId>,
    /// The names it hides: its replaced occurrences' and its assignments',
    /// each once, sorted. Another document of its owner may send a wording
    /// of a group none of them hides written out, if it kept or left it
    /// off (#1527 Decision 55).
    #[serde(default)]
    pub hidden: Vec<NameId>,
}

impl DocumentSummary {
    pub fn of(document: &Document) -> Self {
        Self {
            id: document.id.clone(),
            project: document.project.clone(),
            title: document.title.clone(),
            source_kind: document.source_kind,
            origin: document.origin,
            exclude_from_ai: document.exclude_from_ai,
            scanned: document.scanned,
            created: document.created,
            updated: document.updated,
            source_sha256: (document.original.as_ref()).map(|original| original.sha256.clone()),
            counts: document.counts,
            names: (document.review.as_ref()).map_or_else(Vec::new, names_used),
            hidden: (document.review.as_ref()).map_or_else(Vec::new, names_hidden),
        }
    }
}

/// The names `review` refers to (#1527 Decision 34), each once, sorted.
/// A wording with no mention in its text, found or still pending after an
/// edit, names nothing there.
fn names_used(review: &SavedReview) -> Vec<NameId> {
    let pending: std::collections::HashSet<u64> = review
        .pending
        .iter()
        .map(|mention| mention.wording)
        .collect();
    let names: std::collections::BTreeSet<&NameId> = (review.wordings.iter())
        .flat_map(|wording| {
            let mentioned = !wording.mentions.is_empty() || pending.contains(&wording.id);
            (wording.name.iter().chain(&wording.seed))
                .filter(move |_| mentioned)
                .map(|r| &r.name)
                .chain(&wording.own)
        })
        .chain(review.applied.iter().map(|applied| &applied.name.name))
        .chain(review.assignments.iter().map(|assignment| &assignment.name))
        .collect();
    names.into_iter().cloned().collect()
}

/// The names `review` hides: its replaced occurrences' and its
/// assignments', each once, sorted.
fn names_hidden(review: &SavedReview) -> Vec<NameId> {
    let names: std::collections::BTreeSet<&NameId> = (review.applied.iter())
        .map(|applied| &applied.name.name)
        .chain(review.assignments.iter().map(|assignment| &assignment.name))
        .collect();
    names.into_iter().cloned().collect()
}

/// What an AI Reply belongs to.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReplyOwner {
    /// It restores with the Project's names table.
    Project(String),
    /// It follows the Document: it restores with the Document's own table
    /// while Unfiled and with its Project's once moved into one (#1091
    /// Decision 4).
    Document(String),
}

/// Where the text an AI Reply answers was shared from; it decides the
/// reply's [`ReplyOwner`] (`Vault::save_shared_reply`).
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum SharedFrom {
    /// A Project as a whole, from its page.
    Project(String),
    /// A Document: its Project's when it is in one, else Unfiled.
    Document(String),
}

/// An AI Reply (#1091 Decisions 16 and 18): the pseudonymized text as
/// received and what each alias in it meant when it was saved. Written once.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub id: String,
    pub owner: ReplyOwner,
    pub title: String,
    /// The app it came from, when known.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_app: Option<String>,
    /// As received: aliases, never restored text.
    pub markdown: String,
    /// Seconds since the Unix epoch.
    pub created: u64,
    /// Each alias token in order, with what it reads (#1572); `None`:
    /// none read yet, and it restores nothing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tokens: Option<Vec<NameToken>>,
}

/// One alias token of a saved reply (docs/specs/names-replies.md): its
/// byte span in the reply's markdown and the name it reads; `None`: it
/// names no one.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameToken {
    pub start: usize,
    pub end: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<NameId>,
}

impl NameToken {
    /// A token of `start..end` that reads `name`.
    pub fn new(start: usize, end: usize, name: Option<NameId>) -> Self {
        Self { start, end, name }
    }
}

impl Reply {
    /// Each id it is bound to, once, in order: its tokens' names.
    pub fn bound_ids(&self) -> Vec<&str> {
        let ids: Vec<&str> = (self.tokens.iter().flatten())
            .filter_map(|token| token.name.as_deref())
            .collect();
        let mut once: Vec<&str> = Vec::with_capacity(ids.len());
        for id in ids {
            if !once.contains(&id) {
                once.push(id);
            }
        }
        once
    }
}

/// What a new AI Reply starts with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewReply {
    pub owner: ReplyOwner,
    pub title: String,
    pub source_app: Option<String>,
    /// As received.
    pub markdown: String,
}

/// What a Project page and Home need of an AI Reply; no text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplySummary {
    pub id: String,
    pub owner: ReplyOwner,
    pub title: String,
    pub source_app: Option<String>,
    pub created: u64,
    /// The names its tokens read, each once, sorted: what a `left_off`
    /// wording of its document is read against (Decision 55).
    #[serde(default)]
    pub names: Vec<NameId>,
}

impl ReplySummary {
    pub fn of(reply: &Reply) -> Self {
        let names: std::collections::BTreeSet<&NameId> = (reply.tokens.iter().flatten())
            .filter_map(|token| token.name.as_ref())
            .collect();
        Self {
            id: reply.id.clone(),
            owner: reply.owner.clone(),
            title: reply.title.clone(),
            source_app: reply.source_app.clone(),
            created: reply.created,
            names: names.into_iter().cloned().collect(),
        }
    }
}

/// The user-wide Always and Never lists (Settings › Detection), sealed in
/// `user-lists.enc`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserLists {
    /// Bumped on every change; a handle never writes one older than the
    /// last it wrote.
    pub revision: u64,
    pub lists: Lists,
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdoc_pii::names::NameRef;
    use mdoc_pii::saved::v3::{SavedMention, SavedWording};

    fn wording(id: u64, name: &str, mentioned: bool) -> SavedWording {
        SavedWording {
            id,
            name: Some(NameRef {
                name: name.into(),
                wording: 0,
            }),
            category: None,
            mentions: (mentioned.then_some(0..4)).into_iter().collect(),
            source: None,
            keep: None,
            keep_default: false,
            priority: 0,
            detected: false,
            recognizer: None,
            mid_sentence: false,
            cues: None,
            managed: false,
            own: None,
            seed: None,
            automatic: false,
            every_mention: false,
            surname: false,
        }
    }

    /// Decision 34: a name proposed here with no mention in the text, as
    /// a Project's names are offered to its open members, is not in use;
    /// one with a mention is, and so is one whose pending occurrence an
    /// edit kept while its mentions await rediscovery (Codex on #1713).
    #[test]
    fn a_wording_with_no_mention_uses_no_name() {
        let mut review = SavedReview::default();
        review.wordings.push(wording(1, "aa", true));
        review.wordings.push(wording(2, "bb", false));
        let mut seeded = wording(3, "cc", false);
        seeded.seed = seeded.name.take();
        review.wordings.push(seeded);
        review.wordings.push(wording(4, "dd", false));
        review.pending.push(SavedMention {
            id: 1,
            wording: 4,
            range: 0..4,
        });
        assert_eq!(names_used(&review), ["aa".to_string(), "dd".to_string()]);
    }
}
