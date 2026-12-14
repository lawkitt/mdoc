//! What leaves and comes back read against its owner's table: a reply's
//! tokens (docs/specs/names-replies.md), where a save gives each alias
//! token the id of the name holding that alias and a token restores to the
//! primary wording of the group its name shows in; and every wording a
//! document's text is checked against (docs/specs/names-saved.md).
use super::NamesTable;
use crate::records::{HandedAlias, NameToken, Reply};
use mdoc_pii::names::NameId;
use mdoc_pii::restore::{Origin, RestoreMap, RestoredText};
use std::{collections::HashMap, ops::Range};

impl NamesTable {
    /// Each alias token of `markdown`, read over every alias of the
    /// table, current and earlier, forgotten names' included, with the id
    /// of the name holding it; `None` for one that names no one here. An
    /// alias as written names its holder: the matcher reads a looser
    /// spelling of a generated alias first.
    pub fn name_tokens(&self, markdown: &str) -> Vec<NameToken> {
        self.read_tokens(markdown, &HashMap::new(), &Origin::default())
    }

    /// [`Self::name_tokens`] of a reply to text whose `origin` is known
    /// (#1781): an alias its documents handed out names what every
    /// handoff read it as, or no one where they disagree; one none handed
    /// out names its holder only where `origin` lets it.
    pub fn name_tokens_from(&self, markdown: &str, origin: &Origin) -> Vec<NameToken> {
        self.read_tokens(markdown, &HashMap::new(), origin)
    }

    /// The aliases a text for AI carries, each once, with the name holding
    /// each: first its replaced occurrences, `shown`, each a range of
    /// `markdown` and the name whose alias it shows there, which decide
    /// whatever surrounds them; then, outside them, a token written exactly
    /// as its name's alias, current or earlier. A looser spelling or an
    /// alias-shaped token naming no one is the document's own text, not an
    /// alias handed out.
    pub fn handed_aliases(
        &self,
        markdown: &str,
        shown: &[(Range<usize>, NameId)],
    ) -> Vec<HandedAlias> {
        let mut handed: Vec<HandedAlias> = Vec::new();
        let mut add = |alias: &str, id: &str| {
            if !handed.iter().any(|seen| seen.alias == alias) {
                handed.push(HandedAlias {
                    alias: alias.to_string(),
                    name: Some(id.to_string()),
                });
            }
        };
        let mut occurrences: Vec<&(Range<usize>, NameId)> = shown.iter().collect();
        occurrences.sort_by_key(|(range, _)| range.start);
        for (range, id) in &occurrences {
            let written = markdown.get(range.clone());
            if let Some(written) = written.filter(|w| self.name(id).is_some_and(|n| n.alias == *w))
            {
                add(written, id);
            }
        }
        for token in self.name_tokens(markdown) {
            let range = token.start..token.end;
            let (Some(id), Some(written)) = (token.name, markdown.get(range.clone())) else {
                continue;
            };
            let inside =
                (occurrences.iter()).any(|(r, _)| r.start < range.end && range.start < r.end);
            let exact = self.name(&id).is_some_and(|name| {
                name.alias == written || name.earlier.iter().any(|alias| alias == written)
            });
            if exact && !inside {
                add(written, &id);
            }
        }
        handed
    }

    /// [`Self::name_tokens`] of `markdown`, edited from `stored`: a token
    /// whose alias the stored reply already names takes that id, so after
    /// a move it keeps the translated one whatever the table gives its
    /// alias now (Decision 59), also a spelling the table no longer holds.
    /// Only an alias new to the reply is read from the table.
    pub fn name_tokens_keeping(
        &self,
        markdown: &str,
        stored: &Reply,
        origin: &Origin,
    ) -> Vec<NameToken> {
        let kept: HashMap<&str, &str> = (stored.tokens.iter().flatten())
            .filter_map(|token| {
                let written = stored.markdown.get(token.start..token.end)?;
                Some((written, token.name.as_deref()?))
            })
            .collect();
        self.read_tokens(markdown, &kept, origin)
    }

    /// The tokens of `markdown` as [`RestoreMap::read_reply_from`] reads
    /// them over this table's names, `kept` and `origin`.
    fn read_tokens(
        &self,
        markdown: &str,
        kept: &HashMap<&str, &str>,
        origin: &Origin,
    ) -> Vec<NameToken> {
        (RestoreMap::read_reply_from(&self.views(), markdown, kept, origin).into_iter())
            .map(|(range, name)| NameToken::new(range.start, range.end, name))
            .collect()
    }

    /// `reply` restored from this table: each token as the primary
    /// wording of the group its name shows in, under the alias the token
    /// holds. A token of a forgotten or unknown name, or of a group with
    /// no wording, names no one.
    pub fn restore_reply(&self, reply: &Reply) -> RestoredText {
        match &reply.tokens {
            Some(tokens) => self.restore_tokens(&reply.markdown, tokens),
            None => RestoreMap::default().restore_in_place(&reply.markdown),
        }
    }

    /// `markdown` restored as it would be saved now: [`Self::restore_reply`]
    /// of its [`Self::name_tokens`], for a reply not saved yet.
    pub fn restore_preview(&self, markdown: &str) -> RestoredText {
        self.restore_tokens(markdown, &self.name_tokens(markdown))
    }

    /// [`Self::restore_preview`] as a reply with that `origin` saves.
    pub fn restore_preview_from(&self, markdown: &str, origin: &Origin) -> RestoredText {
        self.restore_tokens(markdown, &self.name_tokens_from(markdown, origin))
    }

    fn restore_tokens(&self, markdown: &str, tokens: &[NameToken]) -> RestoredText {
        let read: Vec<_> = (tokens.iter())
            .map(|token| (token.start..token.end, token.name.clone()))
            .collect();
        RestoreMap::restore_tokens(&self.views(), markdown, &read)
    }
}

#[cfg(test)]
mod tests;
