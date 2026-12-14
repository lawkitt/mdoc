//! What leaves and comes back read against its owner's table: a reply's
//! tokens (docs/specs/names-replies.md), where a save gives each alias
//! token the id of the name holding that alias and a token restores to the
//! primary wording of the group its name shows in; and every wording a
//! document's text is checked against (docs/specs/names-saved.md).
use super::NamesTable;
use crate::records::{HandedAlias, NameToken, Reply};
use mdoc_pii::restore::{RestoreMap, RestoredText};
use std::collections::HashMap;

impl NamesTable {
    /// Each alias token of `markdown`, read over every alias of the
    /// table, current and earlier, forgotten names' included, with the id
    /// of the name holding it; `None` for one that names no one here. An
    /// alias as written names its holder: the matcher reads a looser
    /// spelling of a generated alias first.
    pub fn name_tokens(&self, markdown: &str) -> Vec<NameToken> {
        self.read_tokens(markdown, &HashMap::new())
    }

    /// The aliases a text for AI carries, each once in the order it gives
    /// them, with the name holding each: a token written exactly as its
    /// name's alias, current or earlier. A looser spelling or an
    /// alias-shaped token naming no one is the document's own text, not an
    /// alias handed out.
    pub fn handed_aliases(&self, markdown: &str) -> Vec<HandedAlias> {
        let mut handed: Vec<HandedAlias> = Vec::new();
        for token in self.name_tokens(markdown) {
            let (Some(id), Some(written)) = (token.name, markdown.get(token.start..token.end))
            else {
                continue;
            };
            let exact = self.name(&id).is_some_and(|name| {
                name.alias == written || name.earlier.iter().any(|alias| alias == written)
            });
            if exact && !handed.iter().any(|seen| seen.alias == written) {
                handed.push(HandedAlias {
                    alias: written.to_string(),
                    name: Some(id),
                });
            }
        }
        handed
    }

    /// [`Self::name_tokens`] of `markdown`, edited from `stored`: a token
    /// whose alias the stored reply already names takes that id, so after
    /// a move it keeps the translated one whatever the table gives its
    /// alias now (Decision 59), also a spelling the table no longer holds.
    /// Only an alias new to the reply is read from the table.
    pub fn name_tokens_keeping(&self, markdown: &str, stored: &Reply) -> Vec<NameToken> {
        let kept: HashMap<&str, &str> = (stored.tokens.iter().flatten())
            .filter_map(|token| {
                let written = stored.markdown.get(token.start..token.end)?;
                Some((written, token.name.as_deref()?))
            })
            .collect();
        self.read_tokens(markdown, &kept)
    }

    /// The tokens of `markdown` as [`RestoreMap::read_reply`] reads them
    /// over this table's names and `kept`.
    fn read_tokens(&self, markdown: &str, kept: &HashMap<&str, &str>) -> Vec<NameToken> {
        (RestoreMap::read_reply(&self.views(), markdown, kept).into_iter())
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

    fn restore_tokens(&self, markdown: &str, tokens: &[NameToken]) -> RestoredText {
        let read: Vec<_> = (tokens.iter())
            .map(|token| (token.start..token.end, token.name.clone()))
            .collect();
        RestoreMap::restore_tokens(&self.views(), markdown, &read)
    }
}

#[cfg(test)]
mod tests;
