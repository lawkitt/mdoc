//! An answer from an AI, open: its aliases stay in it, and the names are
//! worked out each time it is shown.
use mdoc_pii::rules::{Names, Number, Reply, ReplyState, Voice};
use mdoc_vault::{Known, Reply as Record, Vault, VaultError};
use std::ops::Range;

pub struct OpenReply {
    id: String,
    title: String,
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
        Self {
            id: record.id.clone(),
            title: record.title.clone(),
            stored: record.open().state,
            reply: record.open(),
            known,
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// As it came, with aliases.
    pub fn text(&self) -> &str {
        &self.reply.state.text
    }

    /// As the user reads it.
    pub fn shown(&mut self) -> String {
        self.known.project().shown(&self.reply)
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

    /// Who is: the alias at `range` means `number`. Stored at once. Refused as
    /// [`VaultError::Changed`] where another window wrote the answer since,
    /// which this one shows now.
    pub fn tell(
        &mut self,
        vault: &Vault,
        range: Range<usize>,
        number: Number,
    ) -> Result<(), VaultError> {
        if self.follow(vault)? {
            return Err(VaultError::Changed);
        }
        self.reply.step();
        (self.known.project()).tell(&mut self.reply, range, number);
        self.save(vault, None)
    }

    /// Stores it, under `title` where one is given. Somebody forgotten
    /// meanwhile is read no more. Refused as [`VaultError::Changed`] where
    /// another window wrote it since.
    pub fn save(&mut self, vault: &Vault, title: Option<String>) -> Result<(), VaultError> {
        let (state, was) = (&self.reply.state, &self.stored);
        let (record, known) = vault.act_on_reply(&self.id, title, |project, reply| {
            if !same(&reply.state, was, project.names) {
                return Err(VaultError::Changed);
            }
            reply.state = read_by(state, project.names);
            Ok(())
        })?;
        self.stored = record.open().state;
        self.reply.state.clone_from(&self.stored);
        self.title = record.title;
        self.known = known;
        Ok(())
    }

    /// The names as they are now, and the answer where another window wrote
    /// it: whether it did. [`VaultError::Changed`] where that would lose what
    /// the user typed here.
    pub fn follow(&mut self, vault: &Vault) -> Result<bool, VaultError> {
        let (record, known) = vault.open_reply(&self.id)?;
        let other = !same(&record.open().state, &self.stored, known.names());
        if other && !same(&self.reply.state, &self.stored, known.names()) {
            return Err(VaultError::Changed);
        }
        if other {
            *self = Self::opened(&record, known);
        } else {
            self.title = record.title;
            self.known = known;
        }
        Ok(other)
    }
}

/// `state` without those who were forgotten.
fn read_by(state: &ReplyState, names: &Names) -> ReplyState {
    let mut state = state.clone();
    (state.names).retain(|(_, number)| names.get(*number).is_some());
    state
}

/// Whether two are the same but for those who were forgotten.
fn same(a: &ReplyState, b: &ReplyState, names: &Names) -> bool {
    read_by(a, names) == read_by(b, names)
}
