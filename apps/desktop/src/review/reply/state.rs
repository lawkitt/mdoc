//! The AI reply box's own state: the reply as pasted, its restoration
//! from the tab's door, and what each edit asks the tab to do.
use crate::review::text;
use mdoc_pii::names::NameView;
use mdoc_pii::restore::{Origin, RestoreMap, RestoredText};
use mdoc_vault::Reply;
use std::{collections::HashMap, ops::Range};

/// What the document view carries out for a reply-box transition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ReplyEffect {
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
/// edit that keeps the reply keeps the ids its aliases bind there, as its
/// save will; only an alias new to the reply is read from the door
/// (names-replies.md, Restoring). The text stays as pasted.
#[derive(Default)]
pub(crate) struct ReplyBox {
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
    /// Bumped whenever `stored` or `origin` changes.
    stored_at: u64,
    /// Where the document's handed-out aliases came from, as the Vault
    /// read it last: an alias new to the reply reads by it, as its save
    /// will (#1781). Until read, any holder.
    origin: Origin,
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
    pub(crate) fn text(&self) -> &str {
        &self.text
    }

    /// Whether there is a reply: the Reply segment shows only then.
    pub(crate) fn exists(&self) -> bool {
        !self.text.trim().is_empty()
    }

    /// Bumped on every change of the restoration.
    pub(crate) fn restorations(&self) -> u64 {
        self.restorations
    }

    /// The user typed, pasted or cleared the box. Any change that leaves a
    /// reply shows the Reply view unless it is already showing, a paste over
    /// an earlier reply included; clearing leaves it.
    pub(crate) fn edited(&mut self, text: &str, showing_reply: bool) -> Vec<ReplyEffect> {
        if text == self.text {
            return Vec::new();
        }
        let had = self.exists();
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
    pub(crate) fn saved_id(&self) -> Option<String> {
        self.saved.as_ref().and_then(|(id, _)| id.clone())
    }

    /// The text and revision to save, when the box holds a reply not
    /// saved as it is now.
    pub(crate) fn unsaved(&self) -> Option<(String, u64)> {
        let current = self
            .saved
            .as_ref()
            .is_some_and(|(_, at)| *at == self.revision);
        (self.exists() && !current).then(|| (self.text.clone(), self.revision))
    }

    /// `reply` saved this box's text at `revision`, read against the
    /// door's table.
    pub(crate) fn mark_saved(&mut self, reply: &Reply, revision: u64) {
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
    pub(crate) fn reread(&mut self, reply: Reply, names: Option<Vec<NameView>>, kept: bool) {
        if self.saved_id().as_deref() == Some(reply.id.as_str()) {
            self.set_stored(Some(Stored { reply, names, kept }));
        }
    }

    /// The document's [`Origin`] as the Vault holds it now.
    pub(crate) fn set_origin(&mut self, origin: Origin) {
        if self.origin != origin {
            self.origin = origin;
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
    pub(crate) fn forget_saved(&mut self, id: &str) {
        if let Some((saved, _)) = self.saved.as_mut()
            && saved.as_deref() == Some(id)
        {
            *saved = None;
            self.set_stored(None);
        }
    }

    /// Whether its text is as reply `id` saved it, and was read by a table
    /// that is not its document's: `id` gone, nothing here reads it right.
    pub(crate) fn read_elsewhere(&self, id: &str) -> bool {
        self.saved_id().as_deref() == Some(id)
            && self.unsaved().is_none()
            && self.stored.as_ref().is_none_or(|stored| !stored.kept)
    }

    /// Whether it holds the text of a reply deleted since.
    pub(crate) fn deleted(&self) -> bool {
        self.exists() && matches!(self.saved, Some((None, _)))
    }

    /// Its reply deleted, the text unsaved again: only an explicit save
    /// (Who is) makes it a new reply, never an autosave.
    pub(crate) fn unsave_forgotten(&mut self) {
        if matches!(self.saved, Some((None, _))) {
            self.saved = None;
        }
    }

    /// Restore from `names`, the door's as they are now, unless the
    /// reply, names and stored reply are what the last restoration used.
    /// Each token restores to the primary wording of the group its name
    /// shows in; one of a forgotten or unknown name stays as written,
    /// unrecognized. Returns whether the restoration changed.
    pub(crate) fn refresh(&mut self, names: Vec<NameView>) -> bool {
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
            return self.read_new(names, &HashMap::new());
        };
        if self.unsaved().is_none() && reply.markdown == self.text {
            let read: Vec<_> = (reply.tokens.iter())
                .map(|token| (token.start..token.end, token.name.clone()))
                .collect();
            let names = own.as_deref().unwrap_or(names);
            return RestoreMap::restore_tokens(names, &self.text, &read);
        }
        if !kept {
            return self.read_new(names, &HashMap::new());
        }
        let tokens = reply.tokens.iter();
        let bound = RestoreMap::kept(
            &reply.markdown,
            tokens.map(|token| (token.start..token.end, token.name.as_deref())),
        );
        // As its save reads it: from the owner's table as reread.
        self.read_new(own.as_deref().unwrap_or(names), &bound)
    }

    /// The box's text restored as its save reads it: `kept` binds the
    /// aliases the reply it saved bound, and an alias new to it reads by
    /// the document's origin.
    fn read_new(&self, names: &[NameView], kept: &HashMap<&str, Option<&str>>) -> RestoredText {
        let read = RestoreMap::read_reply_from(names, &self.text, kept, &self.origin);
        RestoreMap::restore_tokens(names, &self.text, &read)
    }

    /// Whether Copy reply and Open as tab have anything to restore: a reply
    /// with a token its names restore (refresh first).
    pub(crate) fn restorable(&self) -> bool {
        self.exists() && self.restorable
    }

    /// The last restoration (refresh first).
    pub(crate) fn restored(&self) -> &RestoredText {
        &self.restored
    }

    /// "N values restored · M unrecognized": distinct identities restored
    /// and distinct unknown tokens, as Anoni counts. Next
    /// unrecognised still visits every occurrence.
    pub(crate) fn summary(&self) -> String {
        let restored = self.restored.values;
        let unresolved = self.unrecognised();
        text::reply_summary(restored, unresolved)
    }

    /// Distinct unresolved tokens in the restored text.
    pub(crate) fn unrecognised(&self) -> usize {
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
    pub(crate) fn next_unresolved(&mut self) -> Option<Range<usize>> {
        let tokens = &self.restored.unresolved;
        if tokens.is_empty() {
            return None;
        }
        let at = self.next % tokens.len();
        self.next = at + 1;
        Some(tokens[at].clone())
    }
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

    /// Codex on #1724, P1: a forgotten name's custom alias stays as
    /// written in the box, as on the saved page; it is never read as a
    /// looser spelling of another name's alias.
    #[test]
    fn a_forgotten_custom_alias_is_no_spelling_of_another_alias() {
        let mut names = anna();
        names.push(NameView {
            id: "b".into(),
            alias: "PERSON-1".into(),
            custom: true,
            earlier: Vec::new(),
            category: Category::Person,
            wordings: Vec::new(),
            held: Vec::new(),
            corrected: Vec::new(),
            forgotten: true,
            merged_into: None,
        });
        let mut reply = ReplyBox::default();
        reply.edited("PERSON-1 paid PERSON_1.", false);
        reply.refresh(names);
        assert_eq!(reply.restored().text, "PERSON-1 paid Anna Petrova.");
        assert_eq!(reply.restored().unresolved.len(), 1);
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
            owner: mdoc_vault::ReplyOwner::Document("d".into()),
            title: String::new(),
            source_app: None,
            markdown: "PERSON_1 wrote.".into(),
            created: 0,
            tokens: vec![mdoc_vault::NameToken {
                start: 0,
                end: 8,
                name: Some("b".into()),
            }],
        };
        let (_, revision) = reply.unsaved().unwrap();
        reply.mark_saved(&stored, revision);
        reply.reread(stored, Some(boris), true);
        reply.refresh(anna());
        assert_eq!(reply.restored().text, "Boris Ivanov wrote.");
    }

    /// Codex on #1826, P1 4: the box's edit reads its kept alias with the
    /// table it reread, as its save does: there Boris holds `PERSON_1`,
    /// which the move gave away, so it names no one, though the door still
    /// has Anna holding it.
    #[test]
    fn an_edit_with_a_table_its_door_lags_reads_as_its_save() {
        let mut there = anna();
        there[0].alias = "PERSON_2".into();
        there.push(NameView {
            id: "b".into(),
            alias: "PERSON_1".into(),
            wordings: vec![("1".into(), "Boris Ivanov".into())],
            ..anna().remove(0)
        });
        let mut reply = ReplyBox::default();
        reply.edited("PERSON_1 wrote.", false);
        let stored = Reply {
            id: "r".into(),
            owner: mdoc_vault::ReplyOwner::Document("d".into()),
            title: String::new(),
            source_app: None,
            markdown: "PERSON_1 wrote.".into(),
            created: 0,
            tokens: vec![mdoc_vault::NameToken {
                start: 0,
                end: 8,
                name: Some("a".into()),
            }],
        };
        let (_, revision) = reply.unsaved().unwrap();
        reply.mark_saved(&stored, revision);
        reply.reread(stored, Some(there), true);
        let handed = HashMap::from([("PERSON_1".to_string(), None)]);
        reply.set_origin(Origin {
            handed,
            ..Default::default()
        });
        reply.edited("PERSON_1 wrote again.", false);
        reply.refresh(anna());
        assert_eq!(reply.restored().text, "PERSON_1 wrote again.");
    }
}
