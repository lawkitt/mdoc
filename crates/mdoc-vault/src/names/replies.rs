//! What leaves and comes back read against its owner's table: a reply's
//! tokens (docs/specs/names-replies.md), where a save gives each alias
//! token the id of the name holding that alias and a token restores to the
//! primary wording of the group its name shows in; and every wording a
//! document's text is checked against (docs/specs/names-saved.md).
use super::NamesTable;
use crate::records::{HandedAlias, NameToken, Reply};
use crate::replies::{self, Read, Votes};
use mdoc_pii::names::NameId;
use mdoc_pii::restore::{RestoreMap, RestoredText, Spelling, alias_places, read_spellings};
use std::{collections::HashSet, ops::Range};

/// What a table reads of a reply and of a text for AI.
pub trait TableReplies {
    /// The aliases a text for AI carries, each once, with the name holding
    /// each and the other live names of its group: first its replaced occurrences, `shown`, each a range of
    /// `markdown` and the name whose alias it shows there, which decide
    /// whatever surrounds them; then, outside them, a token written exactly
    /// as its name's alias, current or earlier, that is `placed`: one the
    /// document's review shows in its text. Any other is the document's own
    /// word, handed out as no one's: a loose spelling of a generated alias
    /// and one no name has yet too, as a reply may repeat either.
    fn handed_aliases(
        &self,
        markdown: &str,
        shown: &[(Range<usize>, NameId)],
        placed: &HashSet<String>,
    ) -> Vec<HandedAlias>;
    /// `markdown` read by `votes` over this table (#1955 decision 9):
    /// `kept` binds the places it keeps, and each other alias names whom
    /// its records agree on ([`crate::replies::read`]).
    fn name_tokens(&self, markdown: &str, votes: &Votes, kept: &[Read]) -> Vec<NameToken>;
    /// `reply` restored from this table: each token as the primary
    /// wording of the group its name shows in, under the alias the token
    /// holds. A token of a forgotten or unknown name, or of a group with
    /// no wording, names no one.
    fn restore_reply(&self, reply: &Reply) -> RestoredText;
    /// [`Self::restore_reply`], with each place it put a name back and the
    /// name whose alias stood there.
    fn restore_places(&self, reply: &Reply) -> (RestoredText, Vec<(Range<usize>, NameId)>);
    /// `markdown` restored as saving it read by `votes` would restore it
    /// now, for a reply not saved yet.
    fn restore_preview(&self, markdown: &str, votes: &Votes) -> RestoredText;
}

impl TableReplies for NamesTable {
    fn handed_aliases(
        &self,
        markdown: &str,
        shown: &[(Range<usize>, NameId)],
        placed: &HashSet<String>,
    ) -> Vec<HandedAlias> {
        let mut handed: Vec<HandedAlias> = Vec::new();
        let mut add = |alias: &str, id: Option<&NameId>| {
            if !handed.iter().any(|seen| seen.alias == alias) {
                handed.push(HandedAlias {
                    alias: alias.to_string(),
                    name: id.cloned(),
                    with: Vec::new(),
                });
            }
        };
        let mut occurrences: Vec<&(Range<usize>, NameId)> = shown.iter().collect();
        occurrences.sort_by_key(|(range, _)| range.start);
        for (range, id) in &occurrences {
            let written = markdown.get(range.clone());
            if let Some(written) = written.filter(|w| self.name(id).is_some_and(|n| n.alias == *w))
            {
                add(written, Some(id));
            }
        }
        let mut names: Vec<Range<usize>> = (occurrences.iter()).map(|(r, _)| r.clone()).collect();
        let clear = |names: &[Range<usize>], range: &Range<usize>| {
            !(names.iter()).any(|r| r.start < range.end && range.start < r.end)
        };
        let mut words: Vec<String> = Vec::new();
        for (range, id) in exact_aliases(self, markdown) {
            let written = &markdown[range.clone()];
            if !clear(&names, &range) {
                continue;
            }
            if placed.contains(written) {
                add(written, Some(&id));
                names.push(range);
            } else {
                words.push(written.to_string());
            }
        }
        let loose = (alias_places(markdown).into_iter())
            .filter(|(range, _)| clear(&names, range))
            .map(|(_, alias)| alias);
        for word in words.into_iter().chain(loose) {
            add(&word, None);
        }
        // An alias stood for its whole group: the other live members, so
        // a reply reads no one once the group comes apart (the hub's Q1 on
        // #1961).
        let views = self.views();
        for handed in &mut handed {
            let Some(id) = &handed.name else { continue };
            let shown = replies::group(&views, id);
            handed.with = (views.iter())
                .filter(|name| &name.id != id && !name.forgotten)
                .filter(|name| replies::group(&views, &name.id) == shown)
                .map(|name| name.id.clone())
                .collect();
        }
        handed
    }

    fn name_tokens(&self, markdown: &str, votes: &Votes, kept: &[Read]) -> Vec<NameToken> {
        replies::as_tokens(replies::read(&self.views(), votes, markdown, kept))
    }

    fn restore_reply(&self, reply: &Reply) -> RestoredText {
        restore_tokens(self, &reply.markdown, &reply.tokens)
    }

    fn restore_places(&self, reply: &Reply) -> (RestoredText, Vec<(Range<usize>, NameId)>) {
        let map = RestoreMap::from_names(self.views());
        let restored = self.restore_reply(reply);
        let places = (restored.restored.iter())
            .map(|(range, at)| (range.clone(), map.names()[*at].id.clone()))
            .collect();
        (restored, places)
    }

    fn restore_preview(&self, markdown: &str, votes: &Votes) -> RestoredText {
        restore_tokens(self, markdown, &self.name_tokens(markdown, votes, &[]))
    }
}

/// Each token of `markdown` written exactly as a name's alias, current or
/// earlier, with that name's id.
fn exact_aliases(table: &NamesTable, markdown: &str) -> Vec<(Range<usize>, NameId)> {
    let views = table.views();
    // Current aliases first: one that is a name's own names it, never a
    // name that held it before.
    let current = (views.iter()).map(|name| (name, &name.alias, name.custom));
    let earlier = (views.iter())
        .flat_map(|name| (name.earlier.iter()).map(move |alias| (name, alias, false)));
    let all: Vec<_> = current.chain(earlier).collect();
    let spellings: Vec<Spelling<'_>> = (all.iter())
        .map(|(name, alias, custom)| Spelling {
            alias,
            category: name.category,
            custom: *custom,
            wording: (name.wordings.first()).map_or_else(|| "".into(), |(_, w)| w.clone()),
        })
        .collect();
    let owners: Vec<&str> = all.iter().map(|(name, ..)| name.id.as_str()).collect();
    (read_spellings(markdown, &spellings).into_iter())
        .filter_map(|(range, at)| {
            let id = owners[at?];
            let written = markdown.get(range.clone())?;
            let name = table.name(id)?;
            let exact = name.alias == written || name.earlier.iter().any(|alias| alias == written);
            exact.then(|| (range, id.to_string()))
        })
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
