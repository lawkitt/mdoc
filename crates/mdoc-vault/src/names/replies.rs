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

/// What a table reads of a reply and of a text for AI.
pub trait TableReplies {
    /// Each alias token of `markdown`, read over every alias of the
    /// table, current and earlier, forgotten names' included, with the id
    /// of the name holding it; `None` for one that names no one here. An
    /// alias as written names its holder: the matcher reads a looser
    /// spelling of a generated alias first. With `origin` known (#1781),
    /// an alias its documents handed out names what every handoff read it
    /// as, or no one where they disagree; one none handed out names its
    /// holder only where `origin` lets it. `Origin::default()`: no record.
    fn name_tokens(&self, markdown: &str, origin: &Origin) -> Vec<NameToken>;
    /// The aliases a text for AI carries, each once, with the name holding
    /// each: first its replaced occurrences, `shown`, each a range of
    /// `markdown` and the name whose alias it shows there, which decide
    /// whatever surrounds them; then, outside them, a token written exactly
    /// as its name's alias, current or earlier. A looser spelling or an
    /// alias-shaped token naming no one is the document's own text, not an
    /// alias handed out.
    fn handed_aliases(&self, markdown: &str, shown: &[(Range<usize>, NameId)]) -> Vec<HandedAlias>;
    /// [`Self::name_tokens`] of `markdown`, edited from `stored`: a token
    /// whose alias the stored reply already names takes that id, so after
    /// a move it keeps the translated one whatever the table gives its
    /// alias now (Decision 59), also a spelling the table no longer holds.
    /// Only an alias new to the reply is read from the table.
    fn name_tokens_keeping(
        &self,
        markdown: &str,
        stored: &Reply,
        origin: &Origin,
    ) -> Vec<NameToken>;
    /// `reply` restored from this table: each token as the primary
    /// wording of the group its name shows in, under the alias the token
    /// holds. A token of a forgotten or unknown name, or of a group with
    /// no wording, names no one.
    fn restore_reply(&self, reply: &Reply) -> RestoredText;
    /// `markdown` restored as a reply with that `origin` would be saved
    /// now: [`Self::restore_reply`] of its [`Self::name_tokens`], for a
    /// reply not saved yet.
    fn restore_preview(&self, markdown: &str, origin: &Origin) -> RestoredText;
}

impl TableReplies for NamesTable {
    fn name_tokens(&self, markdown: &str, origin: &Origin) -> Vec<NameToken> {
        read_tokens(self, markdown, &HashMap::new(), origin)
    }

    fn handed_aliases(&self, markdown: &str, shown: &[(Range<usize>, NameId)]) -> Vec<HandedAlias> {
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
        for token in self.name_tokens(markdown, &Origin::default()) {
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

    fn name_tokens_keeping(
        &self,
        markdown: &str,
        stored: &Reply,
        origin: &Origin,
    ) -> Vec<NameToken> {
        let tokens = stored.tokens.iter();
        let kept = RestoreMap::kept(
            &stored.markdown,
            tokens.map(|token| (token.start..token.end, token.name.as_deref())),
        );
        read_tokens(self, markdown, &kept, origin)
    }

    fn restore_reply(&self, reply: &Reply) -> RestoredText {
        restore_tokens(self, &reply.markdown, &reply.tokens)
    }

    fn restore_preview(&self, markdown: &str, origin: &Origin) -> RestoredText {
        restore_tokens(self, markdown, &self.name_tokens(markdown, origin))
    }
}

/// The tokens of `markdown` as [`RestoreMap::read_reply_from`] reads
/// them over `table`'s names, `kept` and `origin`.
fn read_tokens(
    table: &NamesTable,
    markdown: &str,
    kept: &HashMap<&str, Option<&str>>,
    origin: &Origin,
) -> Vec<NameToken> {
    (RestoreMap::read_reply_from(&table.views(), markdown, kept, origin).into_iter())
        .map(|(range, name)| NameToken::new(range.start, range.end, name))
        .collect()
}

fn restore_tokens(table: &NamesTable, markdown: &str, tokens: &[NameToken]) -> RestoredText {
    let read: Vec<_> = (tokens.iter())
        .map(|token| (token.start..token.end, token.name.clone()))
        .collect();
    RestoreMap::restore_tokens(&table.views(), markdown, &read)
}

#[cfg(test)]
mod tests;
