//! The AI reply box's own state: the reply as pasted, its restoration
//! from the tab's door, and what each edit asks the tab to do.
use mdoc_pii::names::{NameView, Names};
use mdoc_pii::restore::{RestoreMap, RestoredText};
use mdoc_vault::{
    NamesTable, Owner, Reply, ReplyChange, ReplyOwner, SharedFrom, Vault, VaultError, Votes,
    replies,
};
use std::ops::Range;

/// What the document view carries out for a reply-box transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyEffect {
    /// The reply changed: it is saved once it settles.
    Store,
    /// The box holds a changed reply: show the Reply view.
    ShowReply,
    /// The box was cleared: leave the Reply view.
    LeaveReply,
}

/// The tab's AI reply as pasted, and its restoration from the names its
/// door gives now, read with the reply it saved: a saved box restores its
/// stored tokens from its owner's table, as its Reply page does, and an
/// edit keeps the binding of each token it leaves alone, as its save
/// will; a new token reads by the exit records' votes (names-replies.md,
/// Restoring). The text stays as pasted.
#[derive(Default)]
pub struct ReplyBox {
    text: String,
    revision: u64,
    /// The reply revision, the names and the `stored` change `restored`
    /// was made from.
    made_from: Option<(u64, Vec<NameView>, u64)>,
    restored: RestoredText,
    /// Bumped whenever `restored` changes.
    restorations: u64,
    /// The unresolved token Next unrecognised moves to after the last.
    next: usize,
    /// Whether the last restoration restored a token.
    restorable: bool,
    /// The revision of the box's text last saved, and the AI Reply it
    /// saved: none once that reply was deleted, so the text is not saved
    /// again until it changes.
    saved: Option<(Option<String>, u64)>,
    /// The AI Reply as the Vault holds it, its tokens as read when saved.
    stored: Option<Stored>,
    /// Bumped whenever `stored` or `votes` changes.
    stored_at: u64,
    /// The exit records its document's place reads a reply by, as the
    /// Vault read them last: a new token reads by them, as its save will
    /// (#1955 decision 9). Until read, none: no token names anyone.
    votes: Votes,
    /// Since its last save the whole reply was pasted over, or pasted into
    /// an empty box: its next save keeps no binding (decision 9.5).
    replaced: bool,
}

/// The saved reply, the table it restores from and whether an edit keeps it.
#[derive(PartialEq)]
struct Stored {
    reply: Reply,
    /// Its owner's table, read with it, when that is not the door's as it
    /// is now: a reply a Project owns once its document left, or one read
    /// after a move the door has not followed yet. `None`: the door's.
    names: Option<Vec<NameView>>,
    /// Whether the box's next edit updates it: a reply a Project owns is
    /// kept only while its document is there; else the edit is a new
    /// reply's, read where the document is now.
    kept: bool,
}

impl ReplyBox {
    /// The reply as pasted, aliases and all.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether there is a reply: the Reply segment shows only then.
    pub fn exists(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Bumped on every change of the restoration.
    pub fn restorations(&self) -> u64 {
        self.restorations
    }

    /// The user typed, pasted or cleared the box. Any change that leaves a
    /// reply shows the Reply view unless it is already showing, a paste over
    /// an earlier reply included; clearing leaves it.
    pub fn edited(&mut self, text: &str, showing_reply: bool) -> Vec<ReplyEffect> {
        if text == self.text {
            return Vec::new();
        }
        let had = self.exists();
        if !had {
            self.replaced = true;
        }
        self.text = text.to_owned();
        self.revision += 1;
        self.next = 0;
        if !self.exists() {
            // A cleared box keeps the reply it saved and starts a new one.
            self.saved = None;
            self.set_stored(None);
        }
        let mut effects = vec![ReplyEffect::Store];
        if self.exists() {
            if !showing_reply {
                effects.push(ReplyEffect::ShowReply);
            }
        } else if had {
            effects.push(ReplyEffect::LeaveReply);
        }
        effects
    }

    /// The saved reply this box holds.
    pub fn saved_id(&self) -> Option<String> {
        self.saved.as_ref().and_then(|(id, _)| id.clone())
    }

    /// The text and revision to save, when the box holds a reply not
    /// saved as it is now.
    pub fn unsaved(&self) -> Option<(String, u64)> {
        let current = self
            .saved
            .as_ref()
            .is_some_and(|(_, at)| *at == self.revision);
        (self.exists() && !current).then(|| (self.text.clone(), self.revision))
    }

    /// A paste covered the whole reply: it is a new reply's text, keeping
    /// no binding.
    pub fn pasted_over(&mut self) {
        self.replaced = true;
    }

    /// How its text changed since its last save.
    pub fn change(&self) -> ReplyChange {
        if self.replaced {
            ReplyChange::Replaced
        } else {
            ReplyChange::Edit
        }
    }

    /// `reply` saved this box's text at `revision`, read against the
    /// door's table.
    pub fn mark_saved(&mut self, reply: &Reply, revision: u64) {
        if revision == self.revision {
            self.replaced = false;
        }
        if self.exists() {
            self.saved = Some((Some(reply.id.clone()), revision));
            self.set_stored(Some(Stored {
                reply: reply.clone(),
                names: None,
                kept: true,
            }));
        }
    }

    /// The saved reply as the Vault holds it now, with its owner's table read at that moment (`None`: the
    /// door's) and whether an edit keeps it: kept only while it is the one
    /// this box saved.
    pub fn reread(&mut self, reply: Reply, names: Option<Vec<NameView>>, kept: bool) {
        if self.saved_id().as_deref() == Some(reply.id.as_str()) {
            self.set_stored(Some(Stored { reply, names, kept }));
        }
    }

    /// [`Self::reread`] with its owner's `table` as of one moment
    /// (`Vault::reply_names`): restored from the document's `door` while that
    /// is the same table as read, else from `table`; an edit keeps it while
    /// its owner is where the document is, in `project`.
    pub fn reread_with(
        &mut self,
        reply: Reply,
        table: &NamesTable,
        door: &dyn Names,
        project: Option<&str>,
    ) {
        let names = table.views();
        let own = (door.revision() != table.revision || door.names() != names).then_some(names);
        let kept = match &reply.owner {
            ReplyOwner::Project(id) => project == Some(id.as_str()),
            ReplyOwner::Document(_) => true,
        };
        self.reread(reply, own, kept);
    }

    /// The saved reply could not be read with its owner's table: whom its
    /// tokens name now is not known, and a name forgotten since restores no
    /// more. The box restores none of them until it is read again.
    pub fn unread(&mut self) {
        if let Some(stored) = &mut self.stored
            && stored.names.as_ref().is_none_or(|names| !names.is_empty())
        {
            stored.names = Some(Vec::new());
            self.stored_at += 1;
        }
    }

    /// The votes of its document's place as the Vault holds them now.
    pub fn set_votes(&mut self, votes: Votes) {
        if self.votes != votes {
            self.votes = votes;
            self.stored_at += 1;
        }
    }

    fn set_stored(&mut self, stored: Option<Stored>) {
        if self.stored != stored {
            self.stored = stored;
            self.stored_at += 1;
        }
    }

    /// Reply `id` was deleted: the text as it is stays unsaved, and a
    /// change makes a new reply.
    pub fn forget_saved(&mut self, id: &str) {
        if let Some((saved, _)) = self.saved.as_mut()
            && saved.as_deref() == Some(id)
        {
            *saved = None;
            self.set_stored(None);
        }
    }

    /// Whether its text is as reply `id` saved it, and was read by a table
    /// that is not its document's: `id` gone, nothing here reads it right.
    /// A Project's reply is read elsewhere once its document is no longer
    /// there, a move undone since its save included (#2014, the search's
    /// 3305000064). Votes that could not be read name no place: not
    /// elsewhere (reader S on #2014).
    pub fn read_elsewhere(&self, id: &str) -> bool {
        let left = |stored: &Stored| match &stored.reply.owner {
            ReplyOwner::Project(project) => (self.votes.owner.as_ref())
                .is_some_and(|owner| *owner != Owner::Project(project.clone())),
            ReplyOwner::Document(_) => false,
        };
        self.saved_id().as_deref() == Some(id)
            && self.unsaved().is_none()
            && (self.stored.as_ref()).is_none_or(|stored| !stored.kept || left(stored))
    }

    /// Whether it holds the text of a reply deleted since.
    pub fn deleted(&self) -> bool {
        self.exists() && matches!(self.saved, Some((None, _)))
    }

    /// Its reply deleted, the text unsaved again: only an explicit save
    /// (Who is) makes it a new reply, never an autosave.
    pub fn unsave_forgotten(&mut self) {
        if matches!(self.saved, Some((None, _))) {
            self.saved = None;
        }
    }

    /// Restore from `names`, the door's as they are now, unless the
    /// reply, names and stored reply are what the last restoration used.
    /// Each token restores to the primary wording of the group its name
    /// shows in; one of a forgotten or unknown name stays as written,
    /// unrecognized. Returns whether the restoration changed.
    pub fn refresh(&mut self, names: Vec<NameView>) -> bool {
        if (self.made_from.as_ref()).is_some_and(|(at, made, stored)| {
            *at == self.revision && *made == names && *stored == self.stored_at
        }) {
            return false;
        }
        let restored = self.restore(&names);
        self.made_from = Some((self.revision, names, self.stored_at));
        self.restorable = restored.values > 0;
        if restored == self.restored {
            return false;
        }
        self.restored = restored;
        self.restorations += 1;
        self.next = self.next.min(self.restored.unresolved.len());
        true
    }
    /// The box's text restored from `names`, the door's: as the Vault
    /// restores the reply it saved, from that reply's owner's table, while
    /// it holds that text; else as its save would read it.
    fn restore(&self, names: &[NameView]) -> RestoredText {
        if !self.exists() {
            return RestoredText::default();
        }
        let Some(Stored {
            reply,
            names: own,
            kept,
        }) = &self.stored
        else {
            return self.read_new(names, &[]);
        };
        if self.unsaved().is_none() && reply.markdown == self.text {
            let read: Vec<_> = (reply.tokens.iter())
                .map(|token| (token.start..token.end, token.name.clone()))
                .collect();
            let names = own.as_deref().unwrap_or(names);
            return RestoreMap::restore_tokens(names, &self.text, &read);
        }
        if self.replaced {
            return self.read_new(names, &[]);
        }
        // An edit keeps the names of the tokens it left alone, under
        // another owner too (correction 3).
        let bound = replies::kept(&reply.markdown, &reply.tokens, &self.text);
        // As its save reads it: from the owner's table as reread, or where
        // the document is now once the edit is a new reply's.
        match kept {
            true => self.read_new(own.as_deref().unwrap_or(names), &bound),
            false => self.read_new(names, &bound),
        }
    }

    /// The box's text restored as its save reads it: `kept` binds the
    /// places the reply it saved left alone, and a new token reads by the
    /// votes.
    fn read_new(&self, names: &[NameView], kept: &[replies::Read]) -> RestoredText {
        let read = replies::read(names, &self.votes, &self.text, kept);
        RestoreMap::restore_tokens(names, &self.text, &read)
    }

    /// Whether Copy reply and Open as tab have anything to restore: a reply
    /// with a token its names restore (refresh first).
    pub fn restorable(&self) -> bool {
        self.exists() && self.restorable
    }

    /// The last restoration (refresh first).
    pub fn restored(&self) -> &RestoredText {
        &self.restored
    }

    /// Distinct unresolved tokens in the restored text.
    pub fn unrecognised(&self) -> usize {
        let text = &self.restored.text;
        let tokens: std::collections::HashSet<_> = self
            .restored
            .unresolved
            .iter()
            .filter_map(|range| text.get(range.clone()))
            .collect();
        tokens.len()
    }

    /// The next unresolved token, wrapping after the last.
    pub fn next_unresolved(&mut self) -> Option<Range<usize>> {
        let tokens = &self.restored.unresolved;
        if tokens.is_empty() {
            return None;
        }
        let at = self.next % tokens.len();
        self.next = at + 1;
        Some(tokens[at].clone())
    }
}

/// Save `reply`'s text, unsaved, as a reply titled `title` to text shared
/// from `from`. One fill of the box makes one reply, its id kept across
/// edits: a document promoted from it still finds it. Deleted meanwhile, it
/// is saved anew. The caller gives the reply back with
/// [`ReplyBox::mark_saved`].
pub fn save(
    vault: &Vault,
    reply: &ReplyBox,
    from: &SharedFrom,
    title: String,
    markdown: String,
) -> Result<Reply, VaultError> {
    if let Some(old) = reply.saved_id() {
        let (title, markdown) = (title.clone(), markdown.clone());
        match vault.update_shared_reply(&old, from, title, markdown, reply.change()) {
            Err(VaultError::NotFound { .. }) => {}
            result => return result,
        }
    }
    vault.save_shared_reply(from, title, None, markdown)
}

/// Whether document `document`'s box keeps its text once the document's
/// Project is deleted: its draft goes as the Project's replies did, since
/// read in Unfiled an alias it was pasted with could name someone else
/// (#1892). Only its document's own reply, unedited, stays.
pub fn stays_after_its_project(vault: &Vault, reply: &ReplyBox, document: &str) -> bool {
    let own = ReplyOwner::Document(document.to_owned());
    (reply.unsaved().is_none())
        .then(|| reply.saved_id())
        .flatten()
        .and_then(|id| vault.reply(&id).ok())
        .is_some_and(|saved| saved.owner == own)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mdoc_pii::Category;

    fn anna() -> Vec<NameView> {
        vec![NameView {
            id: "a".into(),
            alias: "PERSON_1".into(),
            custom: false,
            earlier: Vec::new(),
            category: Category::Person,
            wordings: vec![("1".into(), "Anna Petrova".into())],
            held: Vec::new(),
            corrected: Vec::new(),
            forgotten: false,
            merged_into: None,
        }]
    }

    /// Codex on #1738, P2: a reply read with a table its door has not
    /// followed yet, another handle having moved its document between the
    /// two, restores from that table, as its Reply page does.
    #[test]
    fn a_reply_read_with_a_table_its_door_lags_restores_from_that_table() {
        let mut boris = anna();
        boris[0].id = "b".into();
        boris[0].wordings = vec![("1".into(), "Boris Ivanov".into())];
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 wrote.", false);
        let stored = Reply {
            id: "r".into(),
            owner: ReplyOwner::Document("d".into()),
            title: String::new(),
            source_app: None,
            markdown: "PERSON_1 wrote.".into(),
            created: 0,
            version: Default::default(),
            tokens: vec![mdoc_vault::NameToken {
                start: 0,
                end: 8,
                name: Some("b".into()),
            }],
            answers: None,
            names: Vec::new(),
            title_names: Vec::new(),
            read: None,
        };
        let (_, revision) = reply.unsaved().unwrap();
        reply.mark_saved(&stored, revision);
        reply.reread(stored, Some(boris), true);
        reply.refresh(anna());
        assert_eq!(reply.restored().text, "Boris Ivanov wrote.");
    }
}
