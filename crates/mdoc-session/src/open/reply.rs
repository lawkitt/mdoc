//! An answer from an AI, open: its aliases stay in it, and the names are
//! worked out each time it is shown.
use crate::text::RestoredReply;
use mdoc_pii::{
    rules::{Names, Number, Reply, ReplyState},
    wordings::generated_alias,
};
use mdoc_vault::{Known, Reply as Record, SharedFrom, Vault, VaultError};
use std::{collections::BTreeSet, ops::Range};

pub struct OpenReply {
    id: String,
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

    /// The alias, in [`Self::text`], that the user reads from `at` on.
    pub fn alias_at(&mut self, at: usize) -> Option<Range<usize>> {
        let shown = self.restored();
        let marks = shown.restored.iter().chain(&shown.unresolved);
        let before = marks.filter(|mark| mark.range().start < at).count();
        let project = self.known.project();
        let read = project.voices(&self.reply).into_iter();
        let mut aliases: Vec<_> = (read.map(|voice| voice.range))
            .chain(project.unread(&self.reply))
            .collect();
        aliases.sort_by_key(|alias| alias.start);
        aliases.into_iter().nth(before)
    }

    /// Whom an alias may mean, by their words here; two of the same words
    /// each with their alias.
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
        let all: Vec<String> = choices.iter().map(|(_, words)| words.clone()).collect();
        let twice = |words: &String| all.iter().filter(|one| *one == words).count() > 1;
        for (number, words) in &mut choices {
            if let Some(alias) = project.names.alias(*number).filter(|_| twice(words)) {
                *words = format!("{words} ({alias})");
            }
        }
        choices
    }

    /// The aliases that read nobody: the user may say who is meant.
    pub fn unread(&mut self) -> Vec<Range<usize>> {
        self.known.project().unread(&self.reply)
    }

    /// Who is: the alias at `at` means `number`, here and wherever else in
    /// this answer it is read as it is there. Stored at once. Refused as
    /// [`VaultError::Changed`] where another window wrote the answer since, or
    /// made that name another, which this one shows now.
    pub fn tell(
        &mut self,
        vault: &Vault,
        at: Range<usize>,
        number: Number,
    ) -> Result<(), VaultError> {
        let seen = self.known.names().seen(number);
        let other = self.follow(vault)?;
        let state = &self.reply.state;
        let read = |at: &Range<usize>| {
            let mut names = state.names.iter();
            names.find(|(range, _)| range == at).map(|(_, who)| *who)
        };
        // However it writes the alias: "Person 1" is PERSON_1.
        let alias = |at: &Range<usize>| {
            let written = state.text.get(at.clone())?;
            Some(generated_alias(written).unwrap_or_else(|| written.to_owned()))
        };
        let (told, was) = (alias(&at), read(&at));
        let mut places = self.known.project().unread(&self.reply);
        places.extend(state.names.iter().map(|(range, _)| range.clone()));
        places.retain(|range| alias(range) == told && read(range) == was);
        if other || !places.contains(&at) || self.known.names().get(number).is_none() {
            return Err(VaultError::Changed);
        }
        let before = self.reply.clone();
        self.reply.step();
        for range in places {
            (self.known.project()).tell(&mut self.reply, range, number);
        }
        let done = self.store(vault, |names| names.seen(number) == seen);
        if done.is_err() {
            self.reply = before;
            self.follow(vault)?;
        }
        done
    }

    /// Stores it. Somebody forgotten meanwhile is read no more. Refused as
    /// [`VaultError::Changed`] where another window wrote it since. `fits`:
    /// whether it may be stored with the names as they are.
    fn store(
        &mut self,
        vault: &Vault,
        fits: impl FnOnce(&Names) -> bool,
    ) -> Result<(), VaultError> {
        let (state, was) = (&self.reply.state, &self.stored);
        let (record, known) = vault.act_on_reply(&self.id, None, |project, reply| {
            let same = read_by(&reply.state, project.names) == read_by(was, project.names);
            if !same || !fits(project.names) {
                return Err(VaultError::Changed);
            }
            reply.state = read_by(state, project.names);
            Ok(())
        })?;
        self.stored = record.open().state;
        self.learn(known);
        Ok(())
    }

    /// The names as they are now, and the answer where another window wrote
    /// it: whether it did.
    pub fn follow(&mut self, vault: &Vault) -> Result<bool, VaultError> {
        let (record, known) = vault.open_reply(&self.id)?;
        let there = Self::opened(&record, known);
        self.learn(there.known.clone());
        let other = there.stored != self.stored;
        if other {
            *self = there;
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

/// `text` read as a reply to what left from `from` is.
pub fn read_as_reply(
    vault: &Vault,
    from: &SharedFrom,
    text: &str,
) -> Result<RestoredReply, VaultError> {
    let (reply, mut known) = vault.read_answer(from, text)?;
    Ok(RestoredReply::of(&mut known, &reply))
}

/// `state` without those whom `names` don't have.
fn read_by(state: &ReplyState, names: &Names) -> ReplyState {
    let mut state = state.clone();
    (state.names).retain(|(_, number)| names.get(*number).is_some());
    state
}
