//! One open document over the rules of names ([`mdoc_pii::rules`]), for
//! every app: its text and places, what its Project knows, what the user does
//! in it, and its saves. Each action is one commit of the Vault. The editor
//! that shows the text keeps its history; [`undo`] keeps the places that
//! belong to each of its states.
mod decide;
mod edits;
mod reply;
mod scan;
mod undo;
mod view;

pub use decide::{Choice, Reach};
pub use edits::Edit;
pub use reply::OpenReply;
pub use scan::{Looked, Scanned, ToScan};
pub use view::{Hint, Is, Mention, Row, Spot, Who};

use mdoc_pii::rules::{self, Proposal, Refused, State, Way};
use mdoc_vault::{
    Acted, Document as Record, Filed, Known, NewProject, Owner, Project, Unsaved, Vault, VaultError,
};
use std::{
    cell::Cell,
    ops::Range,
    sync::{Arc, Mutex, MutexGuard},
};

/// Why an action was not done. The document is as it was.
#[derive(Debug, thiserror::Error)]
pub enum Undone {
    #[error("{0:?}")]
    Refused(Refused),
    /// It gives a name a number, which only a document in the Vault can: save
    /// it there first.
    #[error("The document is not in the Vault yet.")]
    NotStored,
    #[error(transparent)]
    Vault(VaultError),
}

impl From<VaultError> for Undone {
    fn from(error: VaultError) -> Self {
        match error {
            VaultError::Refused(refused) => Self::Refused(refused),
            error => Self::Vault(error),
        }
    }
}

impl From<Refused> for Undone {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

/// What an action did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Done<T = ()> {
    pub answer: T,
    /// From the text before it to the text now.
    pub edits: Vec<Edit>,
    /// It changed the document, so it is a step of Undo.
    pub step: bool,
}

/// What a document took over from others.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Followed {
    pub edits: Vec<Edit>,
    /// It was read anew, or somebody in its Undo was forgotten: that starts
    /// here.
    pub afresh: bool,
}

/// Where a document is in the Vault.
#[derive(Clone, Debug)]
struct Home {
    id: String,
    /// None: Unfiled.
    project: Option<String>,
    /// Held while it is written, so a save in the background and an action
    /// never cross.
    written: Arc<Mutex<Written>>,
}

impl Home {
    fn of(record: &Record, change: u64) -> Self {
        Self {
            id: record.id.clone(),
            project: record.project.clone(),
            written: Arc::new(Mutex::new(Written {
                revision: record.content_revision,
                change,
            })),
        }
    }

    fn written(&self) -> MutexGuard<'_, Written> {
        self.written.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// The last write of a document.
#[derive(Clone, Copy, Debug)]
struct Written {
    /// Of its record.
    revision: u64,
    /// The [`OpenDocument::change`] it has.
    change: u64,
}

pub struct OpenDocument {
    /// None until the Vault has it.
    home: Option<Home>,
    /// Its `undo` and `redo` stay empty: [`undo::Past`] has them.
    document: rules::Document,
    known: Known,
    /// Raised by each change of the document.
    change: u64,
    /// Raised by each change of the document or of what is known.
    look: u64,
    asked: Asked,
    past: undo::Past,
    scans: scan::Scans,
}

/// What a document asked about at one look.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    look: u64,
    proposals: Vec<Proposal>,
}

/// A document and what is known, to ask off the main thread.
pub struct Look {
    look: u64,
    known: Known,
    document: rules::Document,
}

impl Look {
    pub fn ask(mut self) -> Asked {
        Asked {
            look: self.look,
            proposals: self.known.project().proposals(&self.document),
        }
    }
}

/// A document to save, off the main thread too.
pub struct Save {
    home: Home,
    change: u64,
    document: rules::Document,
}

impl Save {
    /// None when a later state of it is stored already.
    pub fn write(&self, vault: &Vault) -> Result<Option<Acted<()>>, VaultError> {
        write(
            vault,
            &self.home,
            self.change,
            &self.document,
            |_, _| Ok(()),
        )
        .map(Some)
        .or_else(|error| match error {
            Unwritten::Older => Ok(None),
            Unwritten::Vault(error) => Err(error),
        })
    }
}

enum Unwritten {
    Older,
    Vault(VaultError),
}

fn write<T>(
    vault: &Vault,
    home: &Home,
    change: u64,
    document: &rules::Document,
    action: impl FnOnce(&mut rules::Project<'_>, &mut rules::Document) -> Result<T, Refused>,
) -> Result<Acted<T>, Unwritten> {
    let mut written = home.written();
    if written.change > change {
        return Err(Unwritten::Older);
    }
    let unsaved = Unsaved {
        project: home.project.as_deref(),
        revision: written.revision,
        document,
    };
    let acted = (vault.act(&home.id, Some(unsaved), action)).map_err(Unwritten::Vault)?;
    *written = Written {
        revision: acted.record.content_revision,
        change,
    };
    Ok(acted)
}

impl OpenDocument {
    /// A text that the Vault doesn't have yet.
    pub fn new(text: impl Into<String>) -> Self {
        Self::of(None, rules::Document::new("", text), Known::nobody())
    }

    /// Document `id` as it is stored, with an Undo that starts here.
    pub fn open(vault: &Vault, id: &str) -> Result<Self, VaultError> {
        let (record, known) = vault.open_document(id)?;
        Ok(Self::opened(&record, known))
    }

    pub fn opened(record: &Record, known: Known) -> Self {
        let mut document = record.open();
        let mut known = known;
        known.project().refresh(&mut document);
        Self::of(Some(Home::of(record, 0)), document, known)
    }

    fn of(home: Option<Home>, document: rules::Document, known: Known) -> Self {
        let scans = scan::Scans::of(&document);
        Self {
            home,
            document,
            known,
            change: 0,
            look: 1,
            asked: Asked::default(),
            past: undo::Past::default(),
            scans,
        }
    }

    /// The Vault has it now, as `record`, which was made of this text: what
    /// was found and left as is in it stays.
    pub fn stored(&mut self, record: &Record, known: Known) {
        self.document.id.clone_from(&record.id);
        self.home = Some(Home::of(record, 0));
        self.known = known;
        self.look += 1;
        // Its record is of the text alone.
        self.change += 1;
    }

    pub fn id(&self) -> Option<&str> {
        self.home.as_ref().map(|home| home.id.as_str())
    }

    /// The Project it is in; none for an Unfiled one.
    pub fn project(&self) -> Option<&str> {
        self.home.as_ref()?.project.as_deref()
    }

    pub fn text(&self) -> &str {
        &self.document.state.text
    }

    pub fn state(&self) -> &State {
        &self.document.state
    }

    /// Its text with the real words.
    pub fn real_text(&self) -> String {
        self.document.real_text()
    }

    pub fn known(&self) -> &Known {
        &self.known
    }

    /// The names it reads.
    pub fn names(&self) -> &rules::Names {
        self.known.names()
    }

    fn changed(&mut self) {
        self.change += 1;
        self.look += 1;
    }

    // ---- what it asks about ------------------------------------------------

    /// To ask off the main thread; [`Self::take`] takes the answer.
    pub fn look(&self) -> Look {
        Look {
            look: self.look,
            known: self.known.clone(),
            document: self.document.clone(),
        }
    }

    /// False when something changed since the look.
    pub fn take(&mut self, asked: Asked) -> bool {
        let fits = asked.look == self.look;
        if fits {
            self.asked = asked;
        }
        fits
    }

    /// What it asked about at the last look, moved along with the typing
    /// since.
    pub fn last_asked(&self) -> &[Proposal] {
        &self.asked.proposals
    }

    /// Whether [`Self::last_asked`] is of the document as it is.
    pub fn is_asked(&self) -> bool {
        self.asked.look == self.look
    }

    /// What it asks about now.
    pub fn asks(&mut self) -> &[Proposal] {
        if !self.is_asked() {
            self.asked = self.look().ask();
        }
        &self.asked.proposals
    }

    /// What it asked about goes along with `edits`, but for what they touch.
    fn move_asked(&mut self, edits: &[Edit]) {
        if edits.is_empty() {
            return;
        }
        let (mut next, mut moved) = (edits.iter().peekable(), 0isize);
        self.asked.proposals.retain_mut(|one| {
            while let Some(edit) = next.next_if(|edit| edit.range.end <= one.range.start) {
                moved += edit.new.len() as isize - edit.range.len() as isize;
            }
            let start = one.range.start.wrapping_add_signed(moved);
            let whole = next
                .peek()
                .is_none_or(|edit| one.range.end <= edit.range.start);
            one.range = start..start + one.range.len();
            for at in [&mut one.at.start, &mut one.at.end] {
                at.offset = at.offset.wrapping_add_signed(moved);
            }
            whole
        });
    }

    /// Why it may not leave by any way but the user's own copies.
    pub fn ready(&mut self) -> Result<(), Refused> {
        self.known.project().ready(&self.document)
    }

    // ---- actions and saves -------------------------------------------------

    /// One thing the user does: `action` on the document as it is, stored
    /// with its names in one commit. The places before it stay for Undo; the
    /// editor says with [`Self::landed`] which state it is now.
    pub fn act<T>(
        &mut self,
        vault: Option<&Vault>,
        action: impl FnOnce(&mut rules::Project<'_>, &mut rules::Document) -> Result<T, Refused>,
    ) -> Result<Done<T>, Undone> {
        let before = self.document.state.clone();
        let answer = match (&self.home, vault) {
            (Some(home), Some(vault)) => {
                let change = self.change + 1;
                let acted = write(vault, home, change, &self.document, action).map_err(
                    |error| match error {
                        Unwritten::Vault(error) => error.into(),
                        Unwritten::Older => Undone::Vault(VaultError::Changed),
                    },
                )?;
                self.document = acted.record.open();
                self.known = acted.known;
                self.known.project().refresh(&mut self.document);
                acted.answer
            }
            _ => {
                let (mut known, mut document) = (self.known.clone(), self.document.clone());
                let answer = action(&mut known.project(), &mut document)?;
                if known.names() != self.known.names() {
                    return Err(Undone::NotStored);
                }
                self.document = document;
                answer
            }
        };
        self.changed();
        // Where only names changed, such as a label, there is nothing to undo.
        let mut same = rules::Document {
            state: before.clone(),
            ..self.document.clone()
        };
        self.known.project().refresh(&mut same);
        let step = same.state != self.document.state;
        let edits = self.edits_since(&before);
        self.move_asked(&edits);
        if step {
            self.past.leave(before, self.scans.count());
        }
        Ok(Done {
            answer,
            edits,
            step,
        })
    }

    /// Something that changes only names: a label, a category, Add name,
    /// Combine and Separate. No step of Undo.
    pub fn act_on_names<T>(
        &mut self,
        vault: &Vault,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<T, Refused>,
    ) -> Result<Done<T>, Undone> {
        let before = self.document.state.clone();
        // Whom it names may stand in it unsaved.
        self.store(vault)?;
        let home = self.home.as_ref().ok_or(Undone::NotStored)?;
        let (answer, known) = vault.act_on_names(&owner(home), action)?;
        self.learn(known);
        Ok(Done {
            answer,
            edits: self.edits_since(&before),
            step: false,
        })
    }

    fn edits_since(&self, before: &State) -> Vec<Edit> {
        edits::between(before, &self.document.state)
    }

    /// Whether some of it is not stored.
    pub fn is_unsaved(&self) -> bool {
        (self.home.as_ref()).is_none_or(|home| home.written().change < self.change)
    }

    /// What to store, where something is not.
    pub fn to_save(&self) -> Option<Save> {
        let home = self.home.clone()?;
        self.is_unsaved().then(|| Save {
            home,
            change: self.change,
            document: self.document.clone(),
        })
    }

    /// Takes what a [`Save`] learned; the edits that bring its aliases up to
    /// date.
    pub fn saved(&mut self, acted: Acted<()>) -> Vec<Edit> {
        let before = self.document.state.clone();
        self.learn(acted.known);
        self.edits_since(&before)
    }

    /// Stores what is not stored yet.
    pub fn save(&mut self, vault: &Vault) -> Result<Vec<Edit>, Undone> {
        let before = self.document.state.clone();
        self.store(vault)?;
        Ok(self.edits_since(&before))
    }

    fn store(&mut self, vault: &Vault) -> Result<(), Undone> {
        if self.home.is_none() {
            return Err(Undone::NotStored);
        }
        if let Some(acted) = self.to_save().map(|save| save.write(vault)).transpose()? {
            self.learn(acted.map_or_else(|| self.known.clone(), |acted| acted.known));
        }
        Ok(())
    }

    fn learn(&mut self, known: Known) {
        if known != self.known {
            self.known = known;
            self.look += 1;
            let before = self.document.state.clone();
            if self.known.project().refresh(&mut self.document) {
                self.move_asked(&self.edits_since(&before));
            }
        }
    }

    /// What other windows, documents and lists did since: its names as they
    /// are now, or, where it was moved or written itself, all of it as it is
    /// stored.
    pub fn follow(&mut self, vault: &Vault) -> Result<Followed, VaultError> {
        let before = self.document.state.clone();
        let afresh = self.catch_up(vault)?;
        Ok(Followed {
            edits: self.edits_since(&before),
            afresh,
        })
    }

    /// Whether its Undo starts anew.
    fn catch_up(&mut self, vault: &Vault) -> Result<bool, VaultError> {
        let Some(home) = &self.home else {
            return Ok(false);
        };
        let (record, known) = vault.open_document(&home.id)?;
        let moved = record.project != home.project;
        if !moved && record.content_revision == home.written().revision {
            self.learn(known);
            // Its Undo may have had somebody who was forgotten.
            return Ok(self.past.forget(self.known.names()));
        }
        if self.is_unsaved() {
            return Err(match moved {
                true => VaultError::Moved,
                false => VaultError::Changed,
            });
        }
        // What it asked before is no answer now.
        let (change, look) = (self.change, self.look + 1);
        *self = Self::opened(&record, known);
        (self.change, self.look) = (change, look);
        self.home = Some(Home::of(&record, change));
        Ok(true)
    }

    /// Moves it, as it is, into Project `to`, or to Unfiled. What the user did
    /// before stays to be undone. The edits bring its aliases up to date.
    pub fn file(&mut self, vault: &Vault, to: Option<&str>) -> Result<(Filed, Vec<Edit>), Undone> {
        self.filing(|id, unsaved| vault.file_document(id, Some(unsaved), to))
    }

    /// [`Self::file`] into a new Project, set up by `setup`.
    pub fn file_in_new_project(
        &mut self,
        vault: &Vault,
        new: NewProject,
        setup: impl FnOnce(&mut Project),
    ) -> Result<(Filed, Vec<Edit>), Undone> {
        self.filing(|id, unsaved| vault.file_in_new_project(id, Some(unsaved), new, setup))
    }

    fn filing(
        &mut self,
        file: impl FnOnce(&str, Unsaved<'_>) -> Result<Filed, VaultError>,
    ) -> Result<(Filed, Vec<Edit>), Undone> {
        let before = self.document.state.clone();
        let home = self.home.as_ref().ok_or(Undone::NotStored)?;
        let document = rules::Document {
            undo: self.past.states().cloned().collect(),
            ..self.document.clone()
        };
        let mut written = home.written();
        let unsaved = Unsaved {
            project: home.project.as_deref(),
            revision: written.revision,
            document: &document,
        };
        let filed = file(&home.id, unsaved)?;
        // A save that waits is older than this.
        written.change = self.change + 1;
        drop(written);
        self.document = rules::Document {
            undo: Vec::new(),
            ..filed.open.clone()
        };
        self.known = filed.known.clone();
        self.known.project().refresh(&mut self.document);
        self.changed();
        self.home = Some(Home::of(&filed.document, self.change));
        // In a Project a Keep asks again.
        self.asked.proposals.clear();
        let edits = self.edits_since(&before);
        Ok((filed, edits))
    }

    // ---- leaving -----------------------------------------------------------

    /// Its text, or `part` of it, as it leaves by `way`, recorded before this
    /// answers. The edits bring its aliases up to date.
    pub fn let_out(
        &mut self,
        vault: &Vault,
        way: &Way,
        part: Option<Range<usize>>,
    ) -> Result<(String, Vec<Edit>), Undone> {
        let before = self.document.state.clone();
        let real = part.map(|part| before.real(part.start.into())..before.real(part.end.into()));
        self.store(vault)?;
        loop {
            self.catch_up(vault)?;
            let home = self.home.as_ref().ok_or(Undone::NotStored)?;
            let state = &self.document.state;
            let part = (real.as_ref()).map(|real| state.shown(&state.of_real(real)));
            // Another window may rename somebody in between.
            let same = Cell::new(false);
            let left = vault.let_out(&home.id, way.clone(), |text| {
                same.set(text == state.text);
                match same.get() {
                    true => part.clone(),
                    false => Some(0..0),
                }
            })?;
            if same.get() {
                return Ok((left, self.edits_since(&before)));
            }
        }
    }
}

fn owner(home: &Home) -> Owner {
    match &home.project {
        Some(project) => Owner::Project(project.clone()),
        None => Owner::Document(home.id.clone()),
    }
}
