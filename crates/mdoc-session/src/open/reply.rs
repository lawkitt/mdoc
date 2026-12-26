//! An answer from an AI, open: its aliases stay in it, and the names are
//! worked out each time it is shown.
use crate::text::RestoredReply;
use mdoc_pii::rules::{Names, Number, Reply, ReplyState, Voice};
use mdoc_vault::{Known, Reply as Record, ReplyOwner, Vault, VaultError};
use std::{collections::BTreeSet, ops::Range};

pub struct OpenReply {
    id: String,
    title: String,
    owner: ReplyOwner,
    reply: Reply,
    known: Known,
    /// As this window last read or wrote it.
    stored: ReplyState,
}

impl OpenReply {
    pub fn open(vault: &Vault, id: &str) -> Result<Self, VaultError> {
        let (record, known) = vault.open_reply(id)?;
        Ok(Self::opened(&record, known))
    }

    pub fn opened(record: &Record, known: Known) -> Self {
        let mut opened = Self {
            id: record.id.clone(),
            title: record.title.clone(),
            owner: record.owner.clone(),
            stored: record.open().state,
            reply: record.open(),
            known: known.clone(),
        };
        opened.learn(known);
        opened
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// Whose it is.
    pub fn owner(&self) -> &ReplyOwner {
        &self.owner
    }

    /// As it came, with aliases.
    pub fn text(&self) -> &str {
        &self.reply.state.text
    }

    /// As the user reads it.
    pub fn shown(&mut self) -> String {
        self.known.project().shown(&self.reply)
    }

    /// The same, with where each name and each unread alias is in it.
    pub fn restored(&mut self) -> RestoredReply {
        RestoredReply::of(&mut self.known, &self.reply)
    }

    /// Whom an alias that reads nobody may mean, by their words here.
    pub fn choices(&mut self) -> Vec<(Number, String)> {
        let project = self.known.project();
        let roots = (project.names.iter()).filter(|(_, name)| name.into.is_none());
        let mut choices: Vec<_> = roots
            .filter_map(|(number, _)| {
                let (_, words) = project.speaker(number, self.reply.answers.as_deref())?;
                Some((number, words))
            })
            .collect();
        choices.sort_by_key(|(_, words)| words.to_lowercase());
        choices
    }

    /// Whom each alias that reads somebody shows.
    pub fn voices(&mut self) -> Vec<Voice> {
        self.known.project().voices(&self.reply)
    }

    /// The aliases that read nobody: the user may say who is meant.
    pub fn unread(&mut self) -> Vec<Range<usize>> {
        self.known.project().unread(&self.reply)
    }

    /// Text typed over `range` of [`Self::text`], in memory.
    pub fn edit(&mut self, range: Range<usize>, new: &str) {
        self.reply.step();
        (self.known.project()).edit_reply(&mut self.reply, range, new);
    }

    pub fn undo(&mut self) -> bool {
        self.reply.undo()
    }

    pub fn redo(&mut self) -> bool {
        self.reply.redo()
    }

    /// Who is: `alias` means `number` wherever it reads nobody here. Stored at
    /// once. Refused as [`VaultError::Changed`] where another window wrote the
    /// answer since, or made that name another, which this one shows now.
    pub fn tell(&mut self, vault: &Vault, alias: &str, number: Number) -> Result<(), VaultError> {
        let seen = self.known.names().seen(number);
        let other = self.follow(vault)?;
        let mut places = self.unread();
        places.retain(|range| self.text()[range.clone()] == *alias);
        if other || places.is_empty() || self.known.names().get(number).is_none() {
            return Err(VaultError::Changed);
        }
        let before = self.reply.clone();
        self.reply.step();
        for range in places {
            (self.known.project()).tell(&mut self.reply, range, number);
        }
        let done = self.store(vault, None, |names| names.seen(number) == seen);
        if done.is_err() {
            self.reply = before;
            self.follow(vault)?;
        }
        done
    }

    /// Stores it, under `title` where one is given. Somebody forgotten
    /// meanwhile is read no more. Refused as [`VaultError::Changed`] where
    /// another window wrote it since.
    pub fn save(&mut self, vault: &Vault, title: Option<String>) -> Result<(), VaultError> {
        self.store(vault, title, |_| true)
    }

    /// `fits`: whether it may be stored with the names as they are.
    fn store(
        &mut self,
        vault: &Vault,
        title: Option<String>,
        fits: impl FnOnce(&Names) -> bool,
    ) -> Result<(), VaultError> {
        let (state, was) = (&self.reply.state, &self.stored);
        let (record, known) = vault.act_on_reply(&self.id, title, |project, reply| {
            let same = read_by(&reply.state, project.names) == read_by(was, project.names);
            if !same || !fits(project.names) {
                return Err(VaultError::Changed);
            }
            reply.state = read_by(state, project.names);
            Ok(())
        })?;
        self.stored = record.open().state;
        self.title = record.title;
        self.learn(known);
        Ok(())
    }

    /// The names as they are now, and the answer where another window wrote
    /// it: whether it did. [`VaultError::Changed`] where that would lose what
    /// the user typed here.
    pub fn follow(&mut self, vault: &Vault) -> Result<bool, VaultError> {
        let (record, known) = vault.open_reply(&self.id)?;
        let there = Self::opened(&record, known);
        self.learn(there.known.clone());
        let other = there.stored != self.stored;
        if other && self.reply.state != self.stored {
            return Err(VaultError::Changed);
        }
        match other {
            true => *self = there,
            false => self.title = there.title,
        }
        Ok(other)
    }

    /// Whom `known` has no more is read here no more, nor after an Undo.
    fn learn(&mut self, known: Known) {
        let states = self.reply.states().chain([&self.stored]);
        let read = states.flat_map(|state| state.names.iter().map(|(_, number)| *number));
        let gone: BTreeSet<Number> = read
            .filter(|number| known.names().get(*number).is_none())
            .collect();
        self.reply.forget(&gone);
        self.stored = read_by(&self.stored, known.names());
        self.known = known;
    }
}

/// `state` without those whom `names` don't have.
fn read_by(state: &ReplyState, names: &Names) -> ReplyState {
    let mut state = state.clone();
    (state.names).retain(|(_, number)| names.get(*number).is_some());
    state
}
