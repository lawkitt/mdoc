//! One open document over the rules of names ([`mdoc_pii::rules`]), for
//! every app: its text and places, what its Project knows, what the user does
//! in it, and its saves. Each action is one commit of the Vault. The editor
//! that shows the text keeps its history; [`undo`] keeps the places that
//! belong to each of its states.
mod captured;
mod decide;
mod edits;
mod ready;
mod reply;
mod reply_box;
mod scan;
mod selection;
mod settled;
mod undo;
mod view;

pub use captured::{About, Captured, Conversion};
pub use decide::{Choice, Reach, Whom};
pub use edits::Edit;
pub use ready::NotReady;
pub use reply::OpenReply;
pub use reply_box::{ReplyBox, ReplyEffect, read_as_reply};
pub use scan::{Looked, Scanned, ToScan};
pub use selection::SelectionCheck;
pub use view::{Hint, Is, Mention, Row, Spot, Who};

use mdoc_pii::rules::{self, Proposal, Refused, State, Way, Whose};
use mdoc_vault::{
    Acted, Document as Record, Filed, Known, NewProject, Owner, Project, Unsaved, Vault, VaultError,
};
use std::{
    cell::Cell,
    ops::Range,
    sync::{Arc, Mutex, MutexGuard},
};

/// Why an action was not done.
#[derive(Debug, thiserror::Error)]
pub enum Why {
    #[error("{0:?}")]
    Refused(Refused),
    /// It gives a name a number, which only a document in the Vault can: save
    /// it there first.
    #[error("The document is not in the Vault yet.")]
    NotStored,
    /// Another window changed what the user acted on: they see it now, and
    /// may do it again.
    #[error("Another window or app changed this meanwhile.")]
    Elsewhere,
    #[error(transparent)]
    Vault(VaultError),
}

impl From<VaultError> for Why {
    fn from(error: VaultError) -> Self {
        match error {
            VaultError::Refused(refused) => Self::Refused(refused),
            error => Self::Vault(error),
        }
    }
}

impl From<Why> for Undone {
    fn from(why: Why) -> Self {
        Self {
            why,
            followed: Followed::default(),
        }
    }
}

impl From<Refused> for Why {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

/// An action that was not done, and what the document took over from others
/// all the same.
#[derive(Debug, thiserror::Error)]
#[error("{why}")]
pub struct Undone {
    pub why: Why,
    pub followed: Followed,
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

/// What a document took over from others, for the editor to show before
/// anything else happens in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Followed {
    pub edits: Vec<Edit>,
    /// It was read anew, or somebody in it or in its Undo was forgotten: that
    /// starts here.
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
    document: settled::Settled,
    known: Known,
    /// Raised by each change of the document.
    change: u64,
    /// Raised by each change of the document or of what is known.
    look: u64,
    asked: Asked,
    past: undo::Past,
    /// What the editor shows, where that is older than the document.
    shows: Option<State>,
    /// The editor's Undo starts anew, and it doesn't know yet.
    afresh: bool,
    /// A save changed what its Project's other documents read.
    news: bool,
}

/// What a document asked about at one look.
#[derive(Clone, Debug, Default)]
pub struct Asked {
    look: u64,
    proposals: Vec<Proposal>,
    /// Why it may not leave.
    refused: Option<Refused>,
}

/// A document and what is known, to ask off the main thread.
pub struct Look {
    look: u64,
    known: Known,
    document: settled::Settled,
}

impl Look {
    pub fn ask(mut self) -> Asked {
        let project = self.known.project();
        let proposals = project.proposals(&self.document);
        Asked {
            look: self.look,
            refused: project.ready_but(&self.document, &proposals).err(),
            proposals,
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
            None,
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
    known: Option<&Known>,
    action: impl FnOnce(&mut rules::Project<'_>, &mut rules::Document) -> Result<T, Refused>,
) -> Result<Acted<T>, Unwritten> {
    let mut written = home.written();
    if written.change >= change {
        return Err(Unwritten::Older);
    }
    let unsaved = Unsaved {
        project: home.project.as_deref(),
        revision: written.revision,
        document,
        known,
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

    fn of(home: Option<Home>, document: rules::Document, mut known: Known) -> Self {
        Self {
            home,
            document: settled::Settled::of(&known.project(), document),
            known,
            change: 0,
            look: 1,
            asked: Asked::default(),
            past: undo::Past::default(),
            shows: None,
            afresh: false,
            news: false,
        }
    }

    /// The Vault has it now, as `record`, which was made of this text: what
    /// was found and left as is in it stays.
    pub fn stored(&mut self, record: &Record, known: Known) {
        self.home = Some(Home::of(record, 0));
        self.known = known;
        let project = self.known.project();
        (self.document).decide(&project, |_, d| d.id.clone_from(&record.id));
        self.look += 1;
        // Its record is of the text alone.
        if self.document.state != record.open().state {
            self.change += 1;
        }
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

    /// The names it reads.
    pub fn names(&self) -> &rules::Names {
        self.known.names()
    }

    /// All that it knows of them, also of those that stand elsewhere.
    pub fn known(&self) -> &Known {
        &self.known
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
        self.asks();
        self.asked.refused.map_or(Ok(()), Err)
    }

    // ---- actions and saves -------------------------------------------------

    /// What the editor has to show, once.
    fn followed(&mut self) -> Followed {
        let edits = self.shows.take().map(|shown| self.edits_since(&shown));
        Followed {
            edits: edits.unwrap_or_default(),
            afresh: std::mem::take(&mut self.afresh),
        }
    }

    /// The document changes from here on, and the editor shows it as it is.
    fn outpaces(&mut self) {
        if self.shows.is_none() {
            self.shows = Some(self.document.state.clone());
        }
    }

    fn or_undone(&mut self, did: Result<(), Why>) -> Result<Followed, Undone> {
        let followed = self.followed();
        match did {
            Ok(()) => Ok(followed),
            Err(why) => Err(Undone { why, followed }),
        }
    }

    fn told<T>(&mut self, did: Result<(T, bool), Why>) -> Result<Done<T>, Undone> {
        let followed = self.followed();
        match did {
            Ok((answer, step)) => Ok(Done {
                answer,
                edits: followed.edits,
                step,
            }),
            Err(why) => Err(Undone { why, followed }),
        }
    }

    /// Before the user's action: the document is stored and takes over what
    /// others did. Refused where that changed what they act on.
    fn current(&mut self, vault: &Vault) -> Result<(), Why> {
        let (look, asked) = (self.look(), self.is_asked().then(|| self.asked.clone()));
        self.store(vault)?;
        self.catch_up(vault)?;
        let same = |document: &mut Self| {
            if document.look == look.look {
                return true;
            }
            let was = look.known.clone();
            if document.document.state != look.document.state {
                return false;
            }
            let asked = asked.unwrap_or_else(|| look.ask()).proposals;
            // The text says no alias of them yet.
            let mut known = asked.iter().filter_map(|one| match one.whose {
                Whose::Known(number) => Some(number),
                Whose::New(_) => None,
            });
            known.all(|number| was.names().seen(number) == document.names().seen(number))
                && document.asks() == asked
        };
        match !self.afresh && same(self) {
            true => Ok(()),
            false => Err(Why::Elsewhere),
        }
    }

    /// One thing the user does: `action` on the document as it is, stored
    /// with its names in one commit. The places before it stay for Undo; the
    /// editor says with [`Self::landed`] which state it is now.
    pub fn act<T>(
        &mut self,
        vault: Option<&Vault>,
        action: impl FnOnce(&mut rules::Project<'_>, &mut rules::Document) -> Result<T, Refused>,
    ) -> Result<Done<T>, Undone> {
        let did = match vault.filter(|_| self.home.is_some()) {
            Some(vault) => self.act_stored(vault, action),
            None => self.act_unstored(action),
        };
        self.told(did)
    }

    fn act_stored<T>(
        &mut self,
        vault: &Vault,
        action: impl FnOnce(&mut rules::Project<'_>, &mut rules::Document) -> Result<T, Refused>,
    ) -> Result<(T, bool), Why> {
        let mut action = Some(action);
        loop {
            self.current(vault)?;
            let home = self.home.as_ref().ok_or(Why::NotStored)?;
            let once = |p: &mut rules::Project<'_>, d: &mut rules::Document| match action.take() {
                Some(action) => action(p, d),
                None => Err(Refused::Missing),
            };
            let known = Some(&self.known);
            match write(vault, home, self.change + 1, &self.document, known, once) {
                Ok(acted) => {
                    let mut document = acted.record.open();
                    acted.known.clone().project().refresh(&mut document);
                    self.known = acted.known;
                    return Ok((acted.answer, self.did(document)));
                }
                // Others were faster: once more on what they left, if the user
                // sees no change.
                Err(Unwritten::Vault(VaultError::Changed) | Unwritten::Older)
                    if action.is_some() => {}
                Err(Unwritten::Older) => return Err(VaultError::Changed.into()),
                Err(Unwritten::Vault(error)) => return Err(error.into()),
            }
        }
    }

    fn act_unstored<T>(
        &mut self,
        action: impl FnOnce(&mut rules::Project<'_>, &mut rules::Document) -> Result<T, Refused>,
    ) -> Result<(T, bool), Why> {
        let (mut known, mut document) =
            (self.known.clone(), rules::Document::clone(&self.document));
        let answer = action(&mut known.project(), &mut document)?;
        if known.names() != self.known.names() {
            return Err(Why::NotStored);
        }
        Ok((answer, self.did(document)))
    }

    /// An action made it `document`. Whether that is a step of Undo: where
    /// only names changed, such as a label, there is nothing to undo.
    fn did(&mut self, document: rules::Document) -> bool {
        self.outpaces();
        let before = self.document.state.clone();
        (self.document).decide(&self.known.project(), |_, d| *d = document);
        self.changed();
        let mut same = rules::Document {
            state: before.clone(),
            ..rules::Document::clone(&self.document)
        };
        self.known.project().refresh(&mut same);
        let step = same.state != self.document.state;
        self.move_asked(&self.edits_since(&before));
        if step {
            self.past.leave(before, self.document.looked());
        }
        step
    }

    /// Something that changes only names: a label, a category, Add name,
    /// Combine and Separate. No step of Undo.
    pub fn act_on_names<T>(
        &mut self,
        vault: &Vault,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<T, Refused>,
    ) -> Result<Done<T>, Undone> {
        let did = self.names_act(vault, action).map(|answer| (answer, false));
        self.told(did)
    }

    fn names_act<T>(
        &mut self,
        vault: &Vault,
        action: impl FnOnce(&mut rules::Project<'_>) -> Result<T, Refused>,
    ) -> Result<T, Why> {
        let mut action = Some(action);
        loop {
            self.current(vault)?;
            let home = self.home.as_ref().ok_or(Why::NotStored)?;
            let once = |p: &mut rules::Project<'_>| match action.take() {
                Some(action) => action(p),
                None => Err(Refused::Missing),
            };
            match vault.act_on_names(&owner(home), Some(&self.known), once) {
                Ok((answer, known)) => {
                    self.learn(known);
                    return Ok(answer);
                }
                // As in `act_stored`.
                Err(VaultError::Changed) if action.is_some() => {}
                Err(error) => return Err(error.into()),
            }
        }
    }

    pub(crate) fn edits_since(&self, before: &State) -> Vec<Edit> {
        edits::between(before, &self.document.state)
    }

    /// Whether some of it is not stored.
    pub fn is_unsaved(&self) -> bool {
        (self.home.as_ref()).is_none_or(|home| home.written().change < self.change)
    }

    /// Whether an alias in `part` of the text says a known name.
    fn label_says(&self, part: &Range<usize>) -> bool {
        let mut known = self.known.clone();
        let project = known.project();
        project.label_says(&self.document, part).is_some()
    }

    /// `line`, such as its title, as others may see it: with the names it knows
    /// replaced. None where it says one of this text all the same, also run
    /// together ("AnnaFox") or in capitals, or somebody without a number yet:
    /// the next free one would be another person in the next line.
    pub fn masked(&self, line: &str) -> Option<String> {
        let mut known = self.known.clone();
        let replaced = known
            .project()
            .clipboard(line, mdoc_detect::role_words(line));
        let (line, copy) = replaced.ok()?;
        let mut stood = copy.aliases.iter().flat_map(|alias| &alias.stood);
        if stood.any(|(number, _)| self.known.names().get(*number).is_none()) {
            return None;
        }
        // A title may be a file's name: "AnnaFox_lease" says her too, which no
        // rule for a text asks about.
        let said = words_of(&line);
        let mentions = self.mentions();
        let mut names = mentions.iter().filter_map(|one| one.words.as_deref());
        let says = |name: &str| {
            let name = words_of(name).concat();
            !name.is_empty() && (0..said.len()).any(|from| begins(&said[from..], &name))
        };
        (!names.any(says)).then_some(line)
    }

    /// What to store, where something is not.
    pub fn to_save(&self) -> Option<Save> {
        let home = self.home.clone()?;
        self.is_unsaved().then(|| Save {
            home,
            change: self.change,
            document: rules::Document::clone(&self.document),
        })
    }

    /// Takes what a [`Save`] learned. One that failed as
    /// [`VaultError::Changed`] needs [`Self::follow`] first.
    pub fn saved(&mut self, acted: Acted<()>) -> Followed {
        self.news |= self.learn(acted.known);
        self.followed()
    }

    /// Whether a save since the last call changed what its Project's other
    /// documents read: who stands in it, what it asks about, or the names.
    pub fn has_news(&mut self) -> bool {
        std::mem::take(&mut self.news)
    }

    /// Stores what is not stored yet.
    pub fn save(&mut self, vault: &Vault) -> Result<Followed, Undone> {
        let did = self.store(vault);
        self.or_undone(did)
    }

    fn store(&mut self, vault: &Vault) -> Result<(), Why> {
        if self.home.is_none() {
            return Err(Why::NotStored);
        }
        let mut again = true;
        while let Some(save) = self.to_save() {
            match save.write(vault) {
                Ok(acted) => {
                    if let Some(acted) = acted {
                        self.news |= self.learn(acted.known);
                    }
                    break;
                }
                // Somebody in it may only have been forgotten elsewhere.
                Err(VaultError::Changed) if again => {
                    self.catch_up(vault)?;
                    again = false;
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    /// Whether it was news.
    fn learn(&mut self, known: Known) -> bool {
        let news = known != self.known && known.follows(&self.known);
        if news {
            self.known = known;
            self.look += 1;
            let before = self.document.state.clone();
            let project = self.known.project();
            if (self.document).decide(&project, |project, d| project.refresh(d)) {
                self.move_asked(&self.edits_since(&before));
                self.shows.get_or_insert(before);
            }
        }
        news
    }

    /// What other windows, documents and lists did since: its names as they
    /// are now, or, where it was moved or written itself, all of it as it is
    /// stored. An error where that would lose what the user did here.
    pub fn follow(&mut self, vault: &Vault) -> Result<Followed, Undone> {
        let did = self.catch_up(vault).map_err(Why::from);
        self.or_undone(did)
    }

    fn catch_up(&mut self, vault: &Vault) -> Result<(), VaultError> {
        let Some(home) = self.home.clone() else {
            return Ok(());
        };
        // No save in the background writes it between the two.
        let mut written = home.written();
        let (record, known) = vault.open_document(&home.id)?;
        let moved = record.project != home.project;
        let unsaved = written.change < self.change;
        let forgot = unsaved && record.written_revision <= written.revision;
        if !moved && (record.content_revision == written.revision || forgot) {
            let forgot = record.content_revision != written.revision;
            if forgot {
                // What it asked about because of those people stays asked
                // about, which no Undo knows.
                written.revision = record.content_revision;
                self.past = undo::Past::default();
                self.afresh = true;
            }
            let stored = record.open();
            let gone = self.past.forget(&stored.state, known.names());
            self.afresh |= self.forget_gone(&stored.state, known.names(), forgot) || gone;
            self.learn(known);
            if forgot {
                self.document.ask_as(&self.known.project(), &stored);
            }
            return Ok(());
        }
        if unsaved {
            return Err(match moved {
                true => VaultError::Moved,
                false => VaultError::Changed,
            });
        }
        self.outpaces();
        // What it asked before is no answer now.
        let (change, look, shows) = (self.change, self.look + 1, self.shows.take());
        *self = Self::opened(&record, known);
        (self.change, self.look, self.shows) = (change, look, shows);
        self.home = Some(Home::of(&record, change));
        self.afresh = true;
        Ok(())
    }

    /// Moves it, as it is, into Project `to`, or to Unfiled. What the user did
    /// before stays to be undone.
    pub fn file(&mut self, vault: &Vault, to: Option<&str>) -> Result<Done<Filed>, Undone> {
        self.filing(vault, |id, unsaved| {
            vault.file_document(id, Some(unsaved), to)
        })
    }

    /// [`Self::file`] into a new Project, set up by `setup`.
    pub fn file_in_new_project(
        &mut self,
        vault: &Vault,
        new: NewProject,
        setup: impl FnOnce(&mut Project),
    ) -> Result<Done<Filed>, Undone> {
        self.filing(vault, |id, unsaved| {
            vault.file_in_new_project(id, Some(unsaved), new, setup)
        })
    }

    fn filing(
        &mut self,
        vault: &Vault,
        file: impl FnOnce(&str, Unsaved<'_>) -> Result<Filed, VaultError>,
    ) -> Result<Done<Filed>, Undone> {
        let did = (self.current(vault)).and_then(|()| self.filed(file));
        self.told(did.map(|filed| (filed, false)))
    }

    fn filed(
        &mut self,
        file: impl FnOnce(&str, Unsaved<'_>) -> Result<Filed, VaultError>,
    ) -> Result<Filed, Why> {
        let home = self.home.clone().ok_or(Why::NotStored)?;
        let document = rules::Document {
            undo: self.past.states().cloned().collect(),
            ..rules::Document::clone(&self.document)
        };
        let mut written = home.written();
        let unsaved = Unsaved {
            project: home.project.as_deref(),
            revision: written.revision,
            document: &document,
            known: None,
        };
        let filed = file(&home.id, unsaved)?;
        // A save that waits is older than this.
        written.change = self.change + 1;
        drop(written);
        self.outpaces();
        self.known = filed.known.clone();
        (self.document).decide(&self.known.project(), |project, d| {
            *d = rules::Document {
                undo: Vec::new(),
                ..filed.open.clone()
            };
            project.refresh(d);
        });
        self.changed();
        self.home = Some(Home::of(&filed.document, self.change));
        // In a Project a Keep asks again.
        self.asked.proposals.clear();
        Ok(filed)
    }

    // ---- leaving -----------------------------------------------------------

    /// Its text, or `part` of it with each alias it cuts whole, as it leaves
    /// by `way`, recorded before this answers. The user's own copies are what
    /// the window shows, and are never refused: where one can't be recorded,
    /// an answer to it reads nobody.
    pub fn let_out(
        &mut self,
        vault: &Vault,
        way: &Way,
        part: Option<Range<usize>>,
    ) -> Result<Done<String>, Undone> {
        let did = match way {
            Way::ByHand => self.copied(vault, part),
            _ => self.leaving(vault, way, part.as_ref()),
        };
        self.told(did.map(|text| (text, false)))
    }

    fn copied(&mut self, vault: &Vault, part: Option<Range<usize>>) -> Result<String, Why> {
        let mut document = rules::Document::clone(&self.document);
        let project = self.known.project();
        let (text, copy) = project.let_out(&mut document, Way::ByHand, part)?;
        if let Some(id) = self.id() {
            let _ = vault.copied_by_hand(id, copy);
        }
        Ok(text)
    }

    fn leaving(
        &mut self,
        vault: &Vault,
        way: &Way,
        part: Option<&Range<usize>>,
    ) -> Result<String, Why> {
        loop {
            match self.current(vault) {
                // What is to decide in it now says more.
                Err(Why::Elsewhere) => {
                    return Err(self.ready().err().map_or(Why::Elsewhere, Why::from));
                }
                done => done?,
            }
            let home = self.home.as_ref().ok_or(Why::NotStored)?;
            // Another window may write in between.
            let same = Cell::new(false);
            let left = vault.let_out(&home.id, way.clone(), |text| {
                same.set(text == self.text());
                match same.get() {
                    true => part.cloned(),
                    false => Some(0..0),
                }
            })?;
            if same.get() {
                return Ok(left);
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

/// The words of `line` as a reader sees them, in lower case.
fn words_of(line: &str) -> Vec<String> {
    let read = mdoc_pii::view::as_read(line).to_lowercase();
    let words = read.split(|c: char| !c.is_alphanumeric());
    (words.filter(|word| !word.is_empty()))
        .map(str::to_owned)
        .collect()
}

/// Whether some of the first `words`, run together, are `name`.
fn begins(words: &[String], name: &str) -> bool {
    let mut left = name;
    for word in words {
        match left.strip_prefix(word.as_str()) {
            Some("") => return true,
            Some(rest) => left = rest,
            None => return false,
        }
    }
    false
}
