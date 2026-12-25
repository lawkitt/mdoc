//! An answer from an AI, open: its aliases stay in it, and the names are
//! worked out each time it is shown.
use mdoc_pii::rules::{Number, Reply, Voice};
use mdoc_vault::{Known, Reply as Record, Vault, VaultError};
use std::ops::Range;

pub struct OpenReply {
    id: String,
    title: String,
    reply: Reply,
    known: Known,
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

    /// Who is: the alias at `range` means `number`. Stored at once.
    pub fn tell(
        &mut self,
        vault: &Vault,
        range: Range<usize>,
        number: Number,
    ) -> Result<(), VaultError> {
        self.reply.step();
        (self.known.project()).tell(&mut self.reply, range, number);
        self.save(vault, None)
    }

    /// Stores it, under `title` where one is given. Somebody forgotten
    /// meanwhile is read no more.
    pub fn save(&mut self, vault: &Vault, title: Option<String>) -> Result<(), VaultError> {
        let state = self.reply.state.clone();
        let (record, known) = vault.act_on_reply(&self.id, title, |project, reply| {
            reply.state = state;
            let known = |number: &Number| project.names.get(*number).is_some();
            reply.state.names.retain(|(_, number)| known(number));
        })?;
        self.title = record.title;
        self.known = known;
        Ok(())
    }

    /// The names as they are now.
    pub fn follow(&mut self, vault: &Vault) -> Result<(), VaultError> {
        self.known = vault.open_reply(&self.id)?.1;
        Ok(())
    }
}
