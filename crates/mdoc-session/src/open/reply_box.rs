//! The box beside a document: a reply that the user pastes or types there, as
//! the AI wrote it and as the user reads it, following the names. It is saved
//! once it settles; edits while the box holds it replace that saved reply,
//! and clearing the box keeps it.
use super::OpenReply;
use crate::text::RestoredReply;
use mdoc_history::{SourceEdit, inverse_edits};
use mdoc_vault::{ReplyOwner, SharedFrom, Vault, VaultError};
use std::ops::Range;

/// What the document view carries out for a change of the box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReplyEffect {
    /// The reply changed: it is saved once it settles.
    Store,
    /// The box holds a changed reply: show the Reply view.
    ShowReply,
    /// The box was cleared: leave the Reply view.
    LeaveReply,
}

/// The box: a reply as the AI wrote it, and as the user reads it.
#[derive(Default)]
pub struct ReplyBox {
    text: String,
    /// The reply it saved, with what was typed there since.
    saved: Option<OpenReply>,
    /// Something in it is not saved.
    unsaved: bool,
    /// `restored` is not of the text and the names as they are now.
    stale: bool,
    restored: RestoredReply,
    /// It restores nothing, and no alias left its document or Project yet.
    first: bool,
    /// Raised whenever `restored` changes.
    restorations: u64,
    /// The unread alias Next unrecognised moves to after the last.
    next: usize,
}

impl ReplyBox {
    /// The reply with its aliases.
    pub fn text(&self) -> &str {
        &self.text
    }

    /// Whether there is a reply: the Reply segment shows only then.
    pub fn exists(&self) -> bool {
        !self.text.trim().is_empty()
    }

    pub fn restorations(&self) -> u64 {
        self.restorations
    }

    pub fn saved_id(&self) -> Option<&str> {
        self.saved.as_ref().map(OpenReply::id)
    }

    pub fn is_unsaved(&self) -> bool {
        self.exists() && self.unsaved
    }

    /// The user typed, pasted or cleared the box. Any change that leaves a
    /// reply shows the Reply view unless it is already showing; clearing
    /// leaves it, and the reply it saved stays saved. `edits`: the editor's,
    /// where it says them. `over`: a paste over all of it, whose aliases are
    /// read anew, by all that left until now.
    pub fn edited(
        &mut self,
        text: &str,
        edits: &[SourceEdit],
        over: bool,
        showing: bool,
        vault: Option<&Vault>,
    ) -> Vec<ReplyEffect> {
        if text == self.text {
            return Vec::new();
        }
        let had = self.exists();
        let was = std::mem::replace(&mut self.text, text.to_owned());
        self.next = 0;
        self.unsaved = true;
        self.stale = true;
        if !self.exists() {
            self.saved = None;
        } else if let Some(saved) = &mut self.saved {
            if let (true, Some(vault)) = (over, vault) {
                // The save says what is wrong with it, if anything is.
                let _ = saved.follow(vault);
            }
            let made = match over {
                true => vec![(0..saved.text().len(), text)],
                false => made(&was, text, edits),
            };
            for (range, new) in made.into_iter().rev() {
                saved.edit(range, new);
            }
        }
        let mut effects = vec![ReplyEffect::Store];
        if self.exists() {
            if !showing {
                effects.push(ReplyEffect::ShowReply);
            }
        } else if had {
            effects.push(ReplyEffect::LeaveReply);
        }
        effects
    }

    /// Saves it: as the reply to text shared from `document` that it is from
    /// the first time on. Its id.
    pub fn save(
        &mut self,
        vault: &Vault,
        document: &str,
        title: String,
    ) -> Result<Option<String>, VaultError> {
        if !self.is_unsaved() {
            return Ok(self.saved_id().map(str::to_owned));
        }
        match self.saved.as_mut().map(|saved| saved.save(vault, None)) {
            // Deleted, or changed elsewhere: what the user has here is another
            // reply then.
            None | Some(Err(VaultError::NotFound { .. } | VaultError::Changed)) => {
                let from = SharedFrom::Document(document.to_owned());
                let (record, known) = vault.receive_reply(&from, title, None, &self.text)?;
                self.saved = Some(OpenReply::opened(&record, known));
            }
            Some(done) => done?,
        }
        self.unsaved = false;
        self.stale = true;
        Ok(self.saved_id().map(str::to_owned))
    }

    /// Takes over what others did to its reply, its document, now in
    /// `project`, or the names. False where it is to be emptied: its reply was
    /// deleted, or stayed in a Project that its document left.
    pub fn follow(&mut self, vault: &Vault, project: Option<&str>) -> bool {
        self.stale = true;
        let Some(saved) = &mut self.saved else {
            return true;
        };
        match saved.follow(vault) {
            Ok(_) => {}
            Err(VaultError::NotFound { .. }) => return self.unsaved,
            // What was typed here is kept for the next save.
            Err(VaultError::Changed) => return true,
            Err(_) => {
                // Somebody in it may be forgotten since.
                self.stale = false;
                self.show(RestoredReply {
                    text: self.text.clone(),
                    ..RestoredReply::default()
                });
                return true;
            }
        }
        if !self.unsaved {
            self.text = saved.text().to_owned();
        }
        let stays = match saved.owner() {
            ReplyOwner::Project(id) => project == Some(id.as_str()),
            ReplyOwner::Document(_) => true,
        };
        // What was typed in one that is left behind is saved there first.
        stays || (self.unsaved && saved.save(vault, None).is_err())
    }

    /// Reads it anew where something changed: whether it reads otherwise now.
    /// One not saved yet is read as the next save would.
    pub fn refresh(&mut self, vault: Option<&Vault>, document: Option<&str>) -> bool {
        if !std::mem::take(&mut self.stale) {
            return false;
        }
        let restored = match (&mut self.saved, vault, document) {
            _ if !self.text.contains(|c: char| !c.is_whitespace()) => RestoredReply::default(),
            (Some(saved), ..) => saved.restored(),
            (None, Some(vault), Some(document)) => {
                let from = SharedFrom::Document(document.to_owned());
                read_as_reply(vault, &from, &self.text).unwrap_or_else(|_| RestoredReply {
                    text: self.text.clone(),
                    ..RestoredReply::default()
                })
            }
            _ => RestoredReply {
                text: self.text.clone(),
                ..RestoredReply::default()
            },
        };
        self.first = restored.values == 0
            && vault.zip(document).is_some_and(|(vault, id)| {
                (vault.open_document(id)).is_ok_and(|(_, known)| !known.any_copied())
            });
        self.show(restored)
    }

    fn show(&mut self, restored: RestoredReply) -> bool {
        if restored == self.restored {
            return false;
        }
        self.next = self.next.min(restored.unresolved.len());
        self.restored = restored;
        self.restorations += 1;
        true
    }

    /// The names it reads may be others now.
    pub fn outdated(&mut self) {
        self.stale = true;
    }

    /// Whether Copy reply has anything to restore.
    pub fn restorable(&self) -> bool {
        self.exists() && self.restored.values > 0
    }

    pub fn comes_before_a_copy(&self) -> bool {
        self.first
    }

    /// As last read (refresh first).
    pub fn restored(&self) -> &RestoredReply {
        &self.restored
    }

    /// The next alias that reads nobody, wrapping after the last.
    pub fn next_unresolved(&mut self) -> Option<Range<usize>> {
        let unread = &self.restored.unresolved;
        let at = self.next.checked_rem(unread.len())?;
        self.next = at + 1;
        Some(unread[at].range())
    }
}

/// Each of `edits` and what it wrote, where they made `new` of `old`: the box
/// may have changed twice since.
fn made<'t>(old: &str, new: &'t str, edits: &[SourceEdit]) -> Vec<(Range<usize>, &'t str)> {
    let wrote = inverse_edits(edits).into_iter();
    let made = (edits.iter().zip(wrote))
        .map(|(edit, wrote)| Some((edit.range.clone(), new.get(wrote.range)?)));
    match made.collect::<Option<Vec<_>>>() {
        Some(made) if !made.is_empty() && gives(old, &made) == new => made,
        _ => vec![changed(old, new)],
    }
}

/// `old` with the sorted `edits` made in it.
fn gives(old: &str, edits: &[(Range<usize>, &str)]) -> String {
    let (mut text, mut last) = (String::new(), 0);
    for (range, new) in edits {
        text += old.get(last..range.start).unwrap_or_default();
        text += new;
        last = range.end;
    }
    text + old.get(last..).unwrap_or_default()
}

/// Where `new` differs from `old`, and what stands there. Of the places that
/// this may be, the one that begins no later in a word than it must.
fn changed<'t>(old: &str, new: &'t str) -> (Range<usize>, &'t str) {
    let same = |(a, b): &((usize, char), char)| a.1 == *b;
    let start = (old.char_indices().zip(new.chars()))
        .take_while(same)
        .map(|((at, c), _)| at + c.len_utf8())
        .last()
        .unwrap_or(0);
    let end: usize = (old[start..].chars().rev())
        .zip(new[start..].chars().rev())
        .take_while(|(a, b)| a == b)
        .map(|(c, _)| c.len_utf8())
        .sum();
    let (mut was, mut now) = (start..old.len() - end, start..new.len() - end);
    while let Some(last) = old[..was.start].chars().next_back()
        && (last.is_alphanumeric() || last == '_')
        && (was.is_empty() || old[was.clone()].ends_with(last))
        && (now.is_empty() || new[now.clone()].ends_with(last))
        && !(was.is_empty() && now.is_empty())
    {
        let by = last.len_utf8();
        was = was.start - by..was.end - by;
        now = now.start - by..now.end - by;
    }
    (was, &new[now])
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
